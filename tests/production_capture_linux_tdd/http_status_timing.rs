//! Real Caddy pipeline and a deterministic HTTP/1.1 peer for causal boundaries.
use super::*;

#[path = "http_status_phases.rs"]
pub(super) mod phases;
#[path = "http_status_reuse.rs"]
pub(super) mod reuse;
#[path = "http_status_upload.rs"]
mod upload;

const PIPELINE: &[(&str, u16)] = &[
    ("GET", 200),
    ("HEAD", 404),
    ("POST", 503),
    ("HEAD", 200),
    ("GET", 404),
];
pub(super) const METHODS: &[(&str, u16)] = &[
    ("PUT", 201),
    ("PATCH", 409),
    ("DELETE", 410),
    ("OPTIONS", 200),
    ("HEAD", 404),
    ("GET", 503),
];
const GET: &str = "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n";
const EXPECT: &str =
    "POST / HTTP/1.1\r\nHost: localhost\r\nExpect: 100-continue\r\nContent-Length: 4\r\n\r\n";
const CONTINUE: &str = "HTTP/1.1 100 Continue\r\n\r\n";
const HINTS: &str = "HTTP/1.1 103 Early Hints\r\n\r\n";
const NO_CONTENT: &str = "HTTP/1.1 204 No Content\r\n\r\n";
const FIXED_CUT: &str = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabcde";
const CHUNK_CUT: &str = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n6\r\nde";

fn caddy_methods(name: &str) -> &'static [(&'static str, u16)] {
    match name {
        "pipeline" => PIPELINE,
        "methods" => METHODS,
        "server-options" => &[("OPTIONS", 200), ("GET", 404)],
        "timeout-status" => &[("GET", 408), ("GET", 504), ("PUT", 413), ("GET", 200)],
        _ => unreachable!(),
    }
}

struct Case {
    name: &'static str,
    requests: String,
    replies: String,
    outcome: &'static str,
    // Only the three fields an operator can use to identify an exchange.
    expected: Value,
}

impl Case {
    fn pause_after(&self) -> Option<usize> {
        match self.name {
            "read-retry" => Some(NO_CONTENT.len()),
            "header-retry" => Some(1),
            "split-version" => Some(5),
            "split-code" => Some("HTTP/1.1 20".len()),
            "split-reason" => Some("HTTP/1.1 204 ".len()),
            "length-split-digit" => Some("HTTP/1.1 200 OK\r\nContent-Length: 1".len()),
            "length-split-lf" => Some("HTTP/1.1 200 OK\r\nContent-Length: 12\r".len()),
            "split-framing" => Some("HTTP/1.1 200 OK\r\nTrAnSfEr-".len()),
            "body-retry" => Some(NO_CONTENT.len() + CHUNK_CUT.len()),
            _ => None,
        }
    }

    fn upload_headers(&self) -> Option<String> {
        match self.name {
            "continue" | "early-final" => Some(EXPECT.into()),
            "put-continue" => Some(EXPECT.replacen("POST", "PUT", 1)),
            "patch-early-final" => Some(EXPECT.replacen("POST", "PATCH", 1)),
            "upload-resume" => Some(upload::chunk_prefix()),
            _ => None,
        }
    }

    fn request_cuts(&self) -> &'static [usize] {
        const SPLIT_LENGTH: &[usize] = &["POST / HTTP/1.1\r\ncOnTeNt-".len()];
        match self.name {
            "split-head" | "split-patch" => &[2],
            "split-version" => &[10],
            "split-framing" => SPLIT_LENGTH,
            // Keep every write under the segment budget. The last one
            // reaches the frame budget in the middle of a read window.
            "metadata-exact" | "metadata-over" | "metadata-del" | "length-frame-exact"
            | "length-frame-over" => &[1500, 3000, 4500, 6000, 7500],
            _ => &[],
        }
    }
}

fn read_window_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let prefix = "GET / HTTP/1.1\r\nHost: localhost\r\nX-Pad: ";
    // Offsets are relative to the start of the TCP payload. Check the
    // last byte of one block, the first of the next and the step limit.
    for (name, offset, delimiter, outcome) in [
        ("split-crlf", 63, "\r", "framed"),
        ("bad-last", 63, "\x7f\r", "malformed_frame"),
        ("bad-first", 64, "\x7f\r", "malformed_frame"),
        ("exact-budget", 2044, "\r", "framed"),
        ("over-budget", 2045, "\r", "segment_budget_exhausted"),
    ] {
        let pad = "a".repeat(offset - prefix.len());
        cases.push(Case {
            name,
            requests: format!("{prefix}{pad}{delimiter}\n\r\n"),
            replies: NO_CONTENT.into(),
            outcome,
            expected: if outcome == "framed" {
                json!([["GET", [], 204]])
            } else {
                json!([])
            },
        });
    }
    // The next start line is either still in the same read or beyond
    // several blocks. Neither direction may parse a body as a new frame.
    for (name, body) in [
        ("short-skip", "abc".into()),
        ("long-skip", RESPONSE_BODY.repeat(5)),
    ] {
        let length = body.len();
        cases.push(Case {
            name,
            requests: format!(
                "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: {length}\r\n\r\n{body}{GET}"
            ),
            replies: format!(
                "HTTP/1.1 201 Created\r\nContent-Length: {length}\r\n\r\n{body}{NO_CONTENT}"
            ),
            outcome: "framed",
            expected: json!([["POST", [], 201], ["GET", [], 204]]),
        });
    }
    cases
}

fn span_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut add = |name, requests: String, outcome| {
        cases.push(Case {
            name,
            requests,
            replies: NO_CONTENT.into(),
            outcome,
            expected: if outcome == "framed" {
                json!([["GET", [], 204]])
            } else {
                json!([])
            },
        });
    };
    let path = format!("GET /{PATH_MARKER}?a=b");
    let line = format!("{path} HTTP/1.1\r\nHost: localhost\r\n");
    add("split-version", GET.into(), "framed");
    add(
        "bad-version",
        GET.replace("HTTP/1.1", "HTXP/1.1"),
        "malformed_frame",
    );
    add(
        "target-fragment",
        format!("{path}#bad HTTP/1.1\r\n\r\n"),
        "malformed_frame",
    );
    add(
        "name-space",
        format!("{line}X-Long Name: no\r\n\r\n"),
        "malformed_frame",
    );
    add(
        "value-control",
        format!("{line}X-Test: before\x01after\r\n\r\n"),
        "malformed_frame",
    );
    add(
        "ordinary-fields",
        format!(
            "{line}X-Long!#$%&'*+-.^_|~: a\tb\u{e9}\r\nContent-Length-X: not-a-size\r\nTransfer-Encoding-X: identity\r\n\r\n"
        ),
        "framed",
    );
    for (name, field, outcome) in [
        ("empty-ordinary", "X:\r\nY:\t\r\nContent: x\r\n", "framed"),
        (
            "missing-lf",
            "Note: ok\rX: not-another-field\r\n",
            "malformed_frame",
        ),
        ("bad-name-cr", "Content\rLength: 0\r\n", "malformed_frame"),
        (
            "bad-coding-cr",
            "Transfer\rEncoding: chunked\r\n",
            "malformed_frame",
        ),
        (
            "duplicate-length",
            "Content-Length: 0\r\nCoNtEnT-LeNgTh: 0\r\n",
            "malformed_frame",
        ),
        (
            "mixed-framing",
            "Content-Length: 0\r\nTransfer-Encoding: chunked\r\n",
            "unsupported_framing",
        ),
    ] {
        add(name, format!("GET / HTTP/1.1\r\n{field}\r\n"), outcome);
    }
    let prefix = format!("{line}X-Test: ");
    for (name, len, ending, outcome) in [
        ("metadata-exact", 8192, "\r\n\r\n", "framed"),
        ("metadata-over", 8193, "\r\n\r\n", "limit_reached"),
        // DEL is the first byte past the frame limit: limit wins over malformed.
        ("metadata-del", 8197, "\x7f\r\n\r\n", "limit_reached"),
    ] {
        let pad = "a".repeat(len - prefix.len() - ending.len());
        add(name, format!("{prefix}{pad}{ending}"), outcome);
    }
    cases.push(Case {
        name: "split-framing",
        requests: format!("POST / HTTP/1.1\r\ncOnTeNt-LeNgTh: 3\r\n\r\nabc{GET}"),
        replies: format!("HTTP/1.1 200 OK\r\nTrAnSfEr-EnCoDiNg: chunked\r\n\r\n3\r\nabc\r\n0\r\nX-End:\r\n\r\n{NO_CONTENT}"),
        outcome: "framed",
        expected: json!([["POST", [], 200], ["GET", [], 204]]),
    });
    cases.push(Case {
        name: "bad-response-version",
        requests: GET.into(),
        replies: NO_CONTENT.replace("HTTP/1.1", "HTTP/1.0"),
        outcome: "malformed_frame",
        expected: json!([["GET", [], null]]),
    });
    for (name, line, outcome) in [
        ("split-code", "HTTP/1.1 204 No Content", "framed"),
        ("split-reason", "HTTP/1.1 204 No Content", "framed"),
        ("empty-reason", "HTTP/1.1 204 ", "framed"),
        ("code-before-tab", "HTTP/1.1 204\tNo", "malformed_frame"),
        ("code-after-tab", "HTTP/1.1\t204 No", "malformed_frame"),
        ("code-low", "HTTP/1.1 099 Bad", "malformed_frame"),
        ("code-high", "HTTP/1.1 600 Bad", "malformed_frame"),
        ("bad-tens", "HTTP/1.1 2/4 Bad", "malformed_frame"),
        ("bad-units", "HTTP/1.1 20: Bad", "malformed_frame"),
        ("bad-reason", "HTTP/1.1 204 No\x7f", "malformed_frame"),
        (
            "upgrade",
            "HTTP/1.1 101 Switching Protocols",
            "unsupported_framing",
        ),
    ] {
        let status = (outcome == "framed").then_some(204);
        cases.push(Case {
            name,
            requests: GET.into(),
            replies: format!("{line}\r\n\r\n"),
            outcome,
            expected: json!([["GET", [], status]]),
        });
    }
    // The space after 204 falls on the last byte of a read or just beyond it.
    for (name, reason) in [("code-at-edge", "ab"), ("code-over-edge", "abc")] {
        cases.push(Case {
            name,
            requests: GET.into(),
            replies: format!("HTTP/1.1 103 {reason}\r\n\r\n{NO_CONTENT}"),
            outcome: "framed",
            expected: json!([["GET", [103], 204]]),
        });
    }
    cases
}

fn length_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    // HEAD exercises the declared size limit without transferring a 16 MiB body.
    // A following GET catches a length mistakenly applied to the next response.
    for (name, value, outcome) in [
        ("length-max", " 16777216", "framed"),
        ("length-zero-padded", "00000000016777216", "framed"),
        ("length-over", " 16777217", "limit_reached"),
        ("length-over-before-junk", " 16777217x", "limit_reached"),
        ("length-long", " 99999999999999999999", "limit_reached"),
        ("length-empty", " \t", "malformed_frame"),
        ("length-negative", " -1", "malformed_frame"),
        ("length-plus", "+1", "malformed_frame"),
        ("length-inner-space", " 1 2", "malformed_frame"),
        ("length-comma", " 12, 12", "malformed_frame"),
        ("length-control", " 12\x01", "malformed_frame"),
        ("length-missing-lf", " 12\rX: bad", "malformed_frame"),
        (
            "length-duplicate",
            " 12\r\nContent-Length: 12",
            "malformed_frame",
        ),
        (
            "length-and-coding",
            " 12\r\nTransfer-Encoding: chunked",
            "unsupported_framing",
        ),
        ("length-after-coding", " 12", "unsupported_framing"),
    ] {
        let coding = if name == "length-after-coding" {
            "Transfer-Encoding: chunked\r\n"
        } else {
            ""
        };
        let mut requests = "HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n".to_owned();
        let mut replies = format!("HTTP/1.1 200 Test\r\n{coding}Content-Length:{value}\r\n\r\n");
        let expected = if outcome == "framed" {
            requests.push_str(GET);
            replies.push_str(NO_CONTENT);
            json!([["HEAD", [], 200], ["GET", [], 204]])
        } else {
            json!([["HEAD", [], null]])
        };
        cases.push(Case {
            name,
            requests,
            replies,
            outcome,
            expected,
        });
    }
    for (name, value) in [
        ("length-split-digit", " 12"),
        ("length-split-lf", " 12"),
        ("length-no-space", "12"),
        ("length-ows", "\t 0012 \t"),
    ] {
        cases.push(Case {
            name,
            requests: format!("POST / HTTP/1.1\r\nContent-Length:{value}\r\n\r\nabcdefghijkl{GET}"),
            replies: format!(
                "HTTP/1.1 200 OK\r\nContent-Length:{value}\r\n\r\nabcdefghijkl{NO_CONTENT}"
            ),
            outcome: "framed",
            expected: json!([["POST", [], 200], ["GET", [], 204]]),
        });
    }
    for (name, size, outcome) in [
        ("length-segment-exact", 2048, "framed"),
        ("length-segment-over", 2049, "segment_budget_exhausted"),
        ("length-frame-exact", 8192, "framed"),
        ("length-frame-over", 8193, "limit_reached"),
    ] {
        let prefix = "GET / HTTP/1.1\r\nX-Pad: ";
        let suffix = "\r\nContent-Length: 0\r\n\r\n";
        let pad = "a".repeat(size - prefix.len() - suffix.len());
        cases.push(Case {
            name,
            requests: format!("{prefix}{pad}{suffix}"),
            replies: NO_CONTENT.into(),
            outcome,
            expected: if outcome == "framed" {
                json!([["GET", [], 204]])
            } else {
                json!([])
            },
        });
    }
    cases
}

fn cases(mode: &str) -> Vec<Case> {
    let case = |name, requests: String, replies: String, outcome, expected| Case {
        name,
        requests,
        replies,
        outcome,
        expected,
    };
    let head = "HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n";
    let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
    let unsupported = |name, line: &str| {
        case(
            name,
            format!("{line} HTTP/1.1\r\nHost: localhost\r\n\r\n"),
            NO_CONTENT.into(),
            "unsupported_framing",
            json!([]),
        )
    };
    let pending = |name| {
        case(
            name,
            GET.repeat(2),
            NO_CONTENT.into(),
            "awaiting_final",
            json!([["GET", [], 204], ["GET", [], null]]),
        )
    };
    let interrupted = |name, wire: &str| {
        case(
            name,
            GET.repeat(2),
            format!("{NO_CONTENT}{wire}"),
            "partial_response",
            json!([["GET", [], 204], ["GET", [], null]]),
        )
    };
    match mode {
        "timing-read-window" => read_window_cases(),
        "timing-spans" => span_cases(),
        "timing-length" => length_cases(),
        _ if mode.starts_with("timing-reuse-") => vec![reuse::case(mode)],
        "timing-upload" | "timing-upload-half" | "timing-upload-wait" | "timing-upload-caddy" => {
            upload::cases(mode)
        }
        "timing-caddy-cut" => vec![case(
            "proxy-cut",
            format!(
                "POST /{PATH_MARKER}/203 HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nContent-Length: {}\r\n\r\n{REQUEST_BODY}",
                REQUEST_BODY.len()
            ),
            String::new(),
            "partial_response",
            json!([["POST", [], null]]),
        )],
        "timing-body" => vec![
            interrupted("fixed-fin", FIXED_CUT),
            interrupted("fixed-server-reset", FIXED_CUT),
            interrupted("fixed-client-reset", FIXED_CUT),
            interrupted("chunk-fin", CHUNK_CUT),
            interrupted("chunk-server-reset", CHUNK_CUT),
            interrupted("chunk-client-reset", CHUNK_CUT),
            interrupted("chunk-delimiter", &format!("{chunked}3\r\nabc\r")),
            interrupted(
                "chunk-extension",
                &format!("{chunked}3\r\nabc\r\n9;ext=\"private-ext-725"),
            ),
            interrupted(
                "chunk-trailers",
                &format!("{chunked}3\r\nabc\r\n0\r\nX-End: private-trailer-631\r\n"),
            ),
        ],
        "timing-body-wait" => vec![interrupted("chunk-wait", CHUNK_CUT)],
        "timing-wait" => vec![pending("read-timeout")],
        "timing-half" => vec![pending("half-close")],
        "timing-caddy" => ["pipeline", "methods", "server-options", "timeout-status"]
            .into_iter()
            .map(|name| {
                let expected = caddy_methods(name)
                    .iter()
                    .map(|(m, s)| json!([m, [], s]))
                    .collect();
                case(
                    name,
                    String::new(),
                    String::new(),
                    "framed",
                    Value::Array(expected),
                )
            })
            .collect(),
        "timing-wire" => vec![
            case(
                "header-retry",
                GET.into(),
                NO_CONTENT.into(),
                "framed",
                json!([["GET", [], 204]]),
            ),
            case(
                "upload-resume",
                format!("fghi\r\n0\r\n\r\n{GET}"),
                format!("HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n{NO_CONTENT}"),
                "framed",
                json!([["PATCH", [100], 201], ["GET", [], 204]]),
            ),
            case(
                "body-retry",
                GET.repeat(3),
                format!("{NO_CONTENT}{CHUNK_CUT}fghi\r\n0\r\n\r\n{NO_CONTENT}"),
                "framed",
                json!([["GET", [], 204], ["GET", [], 200], ["GET", [], 204]]),
            ),
            case(
                "read-retry",
                GET.repeat(2),
                format!("{NO_CONTENT}HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"),
                "framed",
                json!([["GET", [], 204], ["GET", [], 200]]),
            ),
            case(
                "exactly-eight",
                GET.repeat(8),
                NO_CONTENT.repeat(8),
                "framed",
                Value::Array(vec![json!(["GET", [], 204]); 8]),
            ),
            case(
                "continue",
                format!("data{head}{GET}"),
                format!(
                    "HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n{chunked}{chunked}2\r\nok\r\n0\r\n\r\n"
                ),
                "framed",
                json!([
                    ["POST", [100, 103], 201],
                    ["HEAD", [], 200],
                    ["GET", [], 200]
                ]),
            ),
            case(
                "chunked-upload",
                format!(
                    "POST / HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n12\r\nGET / HTTP/1.1\r\n\r\n\r\n0\r\nX-End: private-trailer-631\r\n\r\n{GET}"
                ),
                format!("{NO_CONTENT}{NO_CONTENT}"),
                "framed",
                json!([["POST", [], 204], ["GET", [], 204]]),
            ),
            case(
                "split-head",
                format!("{head}{GET}"),
                format!("HTTP/1.1 200 OK\r\nContent-Length: 65536\r\n\r\n{NO_CONTENT}"),
                "framed",
                json!([["HEAD", [], 200], ["GET", [], 204]]),
            ),
            case(
                "split-patch",
                format!(
                    "PATCH / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\ndataOPTIONS * HTTP/1.1\r\nHost: localhost\r\n\r\n{GET}"
                ),
                NO_CONTENT.repeat(3),
                "framed",
                json!([["PATCH", [], 204], ["OPTIONS", [], 204], ["GET", [], 204]]),
            ),
            case(
                "put-continue",
                "dataDELETE / HTTP/1.1\r\nHost: localhost\r\n\r\n".into(),
                format!("HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n{NO_CONTENT}"),
                "framed",
                json!([["PUT", [100, 103], 201], ["DELETE", [], 204]]),
            ),
        ],
        "timing-rolling" => {
            let exchanges = format!("{HINTS}{NO_CONTENT}");
            let mut controls = cases("timing-errors");
            controls
                .retain(|case| matches!(case.name, "request-limit" | "interim-limit" | "fresh"));
            controls.insert(
                0,
                case(
                    "interim-pipeline",
                    format!("{}{head}", GET.repeat(7)),
                    format!(
                        "{}{HINTS}HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\n",
                        exchanges.repeat(7)
                    ),
                    "framed",
                    json!([
                        ["GET", [103], 204],
                        ["GET", [103], 204],
                        ["GET", [103], 204],
                        ["HEAD", [103], 200]
                    ]),
                ),
            );
            controls.push(case(
                "rolling-upload",
                format!("{}{EXPECT}ab", GET.repeat(4)),
                format!("{}{CONTINUE}", exchanges.repeat(4)),
                "partial_request",
                Value::Array(vec![json!(["GET", [103], 204]); 3]),
            ));
            controls.push(case(
                "rolling-eof",
                GET.repeat(5),
                format!(
                    "{}HTTP/1.1 200 OK\r\n\r\n{RESPONSE_BODY}",
                    exchanges.repeat(4)
                ),
                "close_delimited",
                json!([
                    ["GET", [103], 204],
                    ["GET", [103], 204],
                    ["GET", [103], 204],
                    ["GET", [], 200]
                ]),
            ));
            controls
        }
        "timing-errors" => vec![
            pending("client-reset"),
            pending("server-reset"),
            case(
                "pending",
                format!("{GET}{head}"),
                format!("{NO_CONTENT}{HINTS}"),
                "awaiting_final",
                json!([["GET", [], 204], ["HEAD", [103], null]]),
            ),
            case(
                "truncated",
                format!("{head}{GET}"),
                format!("{NO_CONTENT}{chunked}4\r\nab"),
                "partial_response",
                json!([["HEAD", [], 204], ["GET", [], null]]),
            ),
            case(
                "extra",
                GET.into(),
                format!("{NO_CONTENT}{NO_CONTENT}"),
                "unmatched_response",
                json!([["GET", [], 204]]),
            ),
            case(
                "incomplete-upload",
                format!("{EXPECT}ab"),
                NO_CONTENT.into(),
                "unmatched_response",
                json!([]),
            ),
            case(
                "early-final",
                "data".into(),
                "HTTP/1.1 413 Too Large\r\nContent-Length: 0\r\n\r\n".into(),
                "unmatched_response",
                json!([["POST", [], null]]),
            ),
            case(
                "patch-early-final",
                "data".into(),
                "HTTP/1.1 413 Too Large\r\nContent-Length: 0\r\n\r\n".into(),
                "unmatched_response",
                json!([["PATCH", [], null]]),
            ),
            case(
                "request-cut",
                format!("{GET}HEA"),
                NO_CONTENT.into(),
                "partial_request",
                json!([["GET", [], 204]]),
            ),
            unsupported("get-star", "GET *"),
            unsupported("bad-star", "OPTIONS */bad"),
            unsupported("method-prefix", "OPTION /"),
            unsupported("method-suffix", "DELETES /"),
            unsupported("method-case", "patch /"),
            case(
                "metadata-budget",
                format!(
                    "GET / HTTP/1.1\r\nHost: localhost\r\nX-Lab: {}\r\n\r\n",
                    "a".repeat(2200)
                ),
                NO_CONTENT.into(),
                "segment_budget_exhausted",
                json!([]),
            ),
            case(
                "request-limit",
                GET.repeat(9),
                NO_CONTENT.repeat(9),
                "limit_reached",
                Value::Array(vec![json!(["GET", [], 204]); 8]),
            ),
            case(
                "interim-limit",
                GET.into(),
                format!("{}{NO_CONTENT}", HINTS.repeat(8)),
                "limit_reached",
                json!([["GET", vec![103; 8], null]]),
            ),
            case(
                "fresh",
                GET.into(),
                NO_CONTENT.into(),
                "framed",
                json!([["GET", [], 204]]),
            ),
        ],
        _ => panic!("unknown HTTP timing peer"),
    }
}

fn receive(stream: &mut TcpStream, bytes: &str) {
    let mut buf = vec![0; bytes.len()];
    stream.read_exact(&mut buf).unwrap();
    assert!(buf == bytes.as_bytes());
}

pub(super) fn wait_for_read_timeout(stream: &mut TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_millis(80)))
        .unwrap();
    assert!(matches!(
        stream.read(&mut [0]).unwrap_err().kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    ));
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
}

pub(super) fn peer(listener: TcpListener, mode: &str, dir: &Path) -> Option<TcpStream> {
    listener.set_nonblocking(true).unwrap();
    for case in cases(mode) {
        let mut accepted = None;
        until(|| {
            accepted = listener.accept().ok();
            accepted.is_some()
        });
        let mut stream = accepted.unwrap().0;
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        stream.set_nodelay(true).unwrap();
        if let Some(headers) = case.upload_headers() {
            receive(&mut stream, &headers);
            if case.name.ends_with("early-final") {
                stream.write_all(&case.replies.as_bytes()[..1]).unwrap();
                receive(&mut stream, &case.requests);
                stream.write_all(&case.replies.as_bytes()[1..]).unwrap();
                continue;
            }
            stream.write_all(CONTINUE.as_bytes()).unwrap();
        }
        let mut from = 0;
        for &cut in case.request_cuts() {
            receive(&mut stream, &case.requests[from..cut]);
            fs::write(dir.join(format!("{}-{cut}", case.name)), []).unwrap();
            from = cut;
        }
        receive(&mut stream, &case.requests[from..]);
        if case.name.ends_with("continue") {
            stream.write_all(HINTS.as_bytes()).unwrap();
            // The final TTFB must include this hold after both informational replies.
            thread::sleep(Duration::from_millis(60));
            stream.write_all(&case.replies.as_bytes()[..1]).unwrap();
            until(|| dir.join(case.name).is_file());
            stream.write_all(&case.replies.as_bytes()[1..]).unwrap();
            continue;
        }
        if let Some(cut) = case.pause_after() {
            stream.write_all(&case.replies.as_bytes()[..cut]).unwrap();
            until(|| dir.join(case.name).is_file());
            stream.write_all(&case.replies.as_bytes()[cut..]).unwrap();
            continue;
        }
        stream.write_all(case.replies.as_bytes()).unwrap();
        match case.name {
            "read-timeout" | "chunk-wait" | "upload-wait" => return Some(stream),
            "half-close" | "upload-half" => {
                assert_eq!(stream.read(&mut [0]).unwrap(), 0);
                return Some(stream);
            }
            name if name.ends_with("server-reset") => {
                until(|| dir.join(name).is_file());
                socket2::SockRef::from(&stream)
                    .set_linger(Some(Duration::ZERO))
                    .unwrap();
            }
            name if name.ends_with("client-reset") => {
                assert_eq!(
                    stream.read(&mut [0]).unwrap_err().kind(),
                    std::io::ErrorKind::ConnectionReset
                );
            }
            _ => {}
        }
    }
    None
}

fn caddy_pipeline(
    stream: &mut TcpStream,
    dir: &Path,
    name: &str,
    start: Instant,
) -> (Vec<u16>, Vec<u64>) {
    let pipeline = caddy_methods(name);
    let mut requests = String::new();
    for (i, &(method, status)) in pipeline.iter().enumerate() {
        let target = match (name, method) {
            ("methods", _) => format!("/{PATH_MARKER}/methods"),
            ("server-options", "OPTIONS") => "*".into(),
            _ => format!("/{PATH_MARKER}/{status}"),
        };
        let connection = if i + 1 == pipeline.len() {
            "close"
        } else {
            "keep-alive"
        };
        requests.push_str(&format!("{method} {target} HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nConnection: {connection}\r\n"));
        match method {
            "PUT" | "POST" => requests.push_str(&format!("Content-Length: {}\r\n\r\n{REQUEST_BODY}", REQUEST_BODY.len())),
            "PATCH" => requests.push_str(&format!("Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{REQUEST_BODY}\r\n4\r\ndata\r\n0\r\n\r\n", REQUEST_BODY.len())),
            _ => requests.push_str("\r\n"),
        }
    }
    stream.write_all(requests.as_bytes()).unwrap();
    pipeline
        .iter()
        .map(|&(m, status)| {
            // No buffered read-ahead: the next byte belongs to this response.
            assert_eq!(stream.peek(&mut [0]).unwrap(), 1);
            let bound = start.elapsed().as_nanos() as u64;
            let actual = if name == "server-options" && m == "OPTIONS" {
                // Server-wide OPTIONS is handled before Caddy's path routes.
                let header = read_header(stream);
                assert!(header.starts_with("HTTP/1.1 200 "));
                assert!(
                    header
                        .lines()
                        .any(|line| line.eq_ignore_ascii_case("content-length: 0"))
                );
                assert!(!header.contains(RESPONSE_HEADER));
                200
            } else {
                read_reply(stream, status, m == "HEAD", dir).0
            };
            (actual, bound)
        })
        .unzip()
}

pub(super) fn client_records(
    mode: &str,
    dir: &Path,
    port: u16,
    record: impl Fn(&str, &TcpStream, Vec<u16>) -> Value,
) -> Vec<Value> {
    let mut records = Vec::new();
    for case in cases(mode) {
        let mut stream = connect(port);
        let start = Instant::now();
        if mode.starts_with("timing-reuse-") {
            return vec![reuse::client(&mut stream, &case, dir, record, start)];
        }
        let mut bounds = Vec::new();
        let statuses = if mode == "timing-caddy" {
            let (codes, observed) = caddy_pipeline(&mut stream, dir, case.name, start);
            bounds = observed;
            codes
        } else if mode == "timing-caddy-cut" {
            stream.write_all(case.requests.as_bytes()).unwrap();
            body::read_proxy_prefix(&mut stream, dir);
            Vec::new()
        } else {
            let upload = case.upload_headers();
            if let Some(headers) = &upload {
                stream.write_all(headers.as_bytes()).unwrap();
                if case.name.ends_with("early-final") {
                    receive(&mut stream, &case.replies[..1]);
                } else {
                    receive(&mut stream, CONTINUE);
                }
            }
            let resumed = (case.name == "upload-resume").then(|| {
                wait_for_read_timeout(&mut stream);
                Instant::now()
            });
            let mut from = 0;
            for &cut in case.request_cuts() {
                stream
                    .write_all(&case.requests.as_bytes()[from..cut])
                    .unwrap();
                until(|| dir.join(format!("{}-{cut}", case.name)).is_file());
                if case.name == "split-patch" {
                    wait_for_read_timeout(&mut stream);
                }
                from = cut;
            }
            stream.write_all(&case.requests.as_bytes()[from..]).unwrap();
            if let Some(resumed) = resumed {
                receive(&mut stream, &case.replies[..1]);
                bounds.push(resumed.elapsed().as_nanos() as u64);
            } else if case.name.ends_with("continue") {
                receive(&mut stream, HINTS);
                receive(&mut stream, &case.replies[..1]);
                bounds.push(start.elapsed().as_nanos() as u64);
                fs::write(dir.join(case.name), []).unwrap();
            }
            let offset = if let Some(cut) = case.pause_after() {
                receive(&mut stream, &case.replies[..cut]);
                if matches!(case.name, "body-retry" | "header-retry") {
                    bounds.push(start.elapsed().as_nanos() as u64);
                }
                wait_for_read_timeout(&mut stream);
                fs::write(dir.join(case.name), []).unwrap();
                cut
            } else {
                usize::from(upload.is_some())
            };
            receive(&mut stream, &case.replies[offset..]);
            Vec::new()
        };
        let mut client = record(case.name, &stream, statuses);
        match case.name {
            "proxy-cut" => {
                client["proxy_end"] = match stream.read(&mut [0]) {
                    Ok(0) => json!("server_fin"),
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {
                        json!("server_reset")
                    }
                    _ => panic!("proxy did not terminate the truncated body"),
                };
            }
            name if name.ends_with("client-reset") => socket2::SockRef::from(&stream)
                .set_linger(Some(Duration::ZERO))
                .unwrap(),
            name if name.ends_with("server-reset") => {
                fs::write(dir.join(name), []).unwrap();
                assert_eq!(
                    stream.read(&mut [0]).unwrap_err().kind(),
                    std::io::ErrorKind::ConnectionReset
                );
            }
            "upload-proxy" => {
                wait_for_read_timeout(&mut stream);
                fs::write(dir.join("stop-before-fin"), []).unwrap();
                until(|| dir.join("detached").is_file());
            }
            "half-close" | "read-timeout" | "chunk-wait" | "upload-half" | "upload-wait" => {
                if matches!(case.name, "half-close" | "upload-half") {
                    stream.shutdown(std::net::Shutdown::Write).unwrap();
                }
                wait_for_read_timeout(&mut stream);
                fs::write(dir.join("stop-before-fin"), []).unwrap();
                assert_eq!(stream.read(&mut [0]).unwrap(), 0);
            }
            _ => assert_eq!(stream.read(&mut [0]).unwrap(), 0),
        }
        client["elapsed_ns"] = json!(start.elapsed().as_nanos() as u64);
        client["first_byte_bounds_ns"] = json!(bounds);
        records.push(client);
    }
    records
}

pub(super) fn compare(
    mode: &str,
    scope: &Scope,
    port: u16,
    exit: i32,
    report: &Value,
    clients: &[Value],
) -> Value {
    let incomplete = !matches!(
        mode,
        "timing-caddy" | "timing-wire" | "timing-reuse-idle" | "timing-reuse-recovered"
    );
    let rows = report["connections"].as_array().unwrap();
    assert_eq!(clients.len(), cases(mode).len());
    assert_eq!(rows.len(), clients.len());
    let mut results = json!({});
    for (case, client) in cases(mode).into_iter().zip(clients) {
        assert_eq!(case.name, client["name"]);
        let row = rows
            .iter()
            .find(|r| r["socket_cookie"] == client["socket_cookie"])
            .unwrap();
        assert_eq!(row["outcome"], case.outcome, "{}", case.name);
        let tx = row["transactions"].as_array().unwrap();
        let mut expected = json!({"socket_cookie":client["socket_cookie"],"local_port":client["local_port"],
            "outcome":case.outcome,"transactions":tx});
        if mode == "timing-rolling" {
            expected["first_transaction_index"] = json!(match case.name {
                "interim-pipeline" => 4,
                "rolling-upload" | "rolling-eof" => 1,
                _ => 0,
            });
        }
        let signal = match case.name {
            "proxy-cut" => Some(client["proxy_end"].as_str().unwrap()),
            "read-timeout" | "chunk-wait" | "upload-wait" | "upload-proxy" => Some("open_at_stop"),
            "reuse-wait" | "reuse-response" | "reuse-upload" => Some("open_at_stop"),
            "half-close" | "upload-half" => Some("client_fin_only"),
            "pending" | "rolling-upload" => Some("server_fin"),
            name if name.ends_with("client-reset") => Some("client_reset"),
            name if name.ends_with("server-reset") => Some("server_reset"),
            _ if case.outcome == "partial_response" => Some("server_fin"),
            "early-final" | "patch-early-final" | "upload-reject" => Some("early_error_headers"),
            "incomplete-upload" => Some("early_final_headers"),
            _ if mode == "timing-upload" => Some("server_fin"),
            _ => None,
        };
        if let Some(signal) = signal {
            expected["pending_signal"] = json!(signal);
        }
        if matches!(case.name, "request-limit" | "interim-limit") {
            expected["frame_limit"] = json!({
                "per_direction":8, "request":case.name == "request-limit", "response":true
            });
        }
        if let Some(progress) = expected_progress(case.name) {
            expected["body_progress"] = progress;
        }
        if let Some(progress) = upload::expected(case.name) {
            expected["upload_progress"] = progress;
        }
        if let Some(state) = reuse::check_open(case.name, row, client) {
            expected["open_state"] = state;
        }
        assert_eq!(row, &expected, "{}", case.name);
        let mut actual = Vec::new();
        for (i, t) in tx.iter().enumerate() {
            let elapsed = &t["final_ttfb_ns"];
            if t["status"].is_null() {
                assert!(elapsed.is_null());
            } else {
                let ns = elapsed.as_u64().unwrap();
                assert!(ns <= client["elapsed_ns"].as_u64().unwrap());
                if case.name == "read-retry" && i == 1 {
                    assert!(ns >= 80_000_000);
                }
                if (case.name == "body-retry" && i == 1) || case.name == "header-retry" {
                    // The pause was after the first response byte, not before.
                    assert!(ns <= client["first_byte_bounds_ns"][0].as_u64().unwrap());
                }
                if mode == "timing-caddy"
                    || (i == 0 && (case.name.ends_with("continue") || case.name == "upload-resume"))
                {
                    assert!(ns <= client["first_byte_bounds_ns"][i].as_u64().unwrap());
                }
                if case.name.ends_with("continue") && i == 0 {
                    assert!(
                        ns >= 60_000_000,
                        "timed an interim instead of the final response"
                    );
                }
            }
            phases::check(t, client, i, mode.starts_with("timing-reuse-"));
            actual.push(json!([t["method"], t["interim_statuses"], t["status"]]));
        }
        assert_eq!(Value::Array(actual), case.expected, "{}", case.name);
        results[case.name] = json!({"outcome":case.outcome,"transactions":case.expected});
        if let Some(state) = row.get("open_state") {
            results[case.name]["open_phases"] = state["phases"].clone();
        }
        if mode.starts_with("timing-reuse-") {
            results[case.name]["client_statuses"] = client["client_statuses"].clone();
        }
        for field in [
            "body_progress",
            "upload_progress",
            "frame_limit",
            "first_transaction_index",
        ] {
            if let Some(progress) = row.get(field) {
                results[case.name][field] = progress.clone();
            }
        }
        if let Some(signal) = signal {
            results[case.name]["pending_signal"] = json!(signal);
        }
        if mode == "timing-caddy" {
            assert_eq!(
                client["client_statuses"],
                json!(
                    caddy_methods(case.name)
                        .iter()
                        .map(|p| p.1)
                        .collect::<Vec<_>>()
                )
            );
            results[case.name]["client_statuses"] = client["client_statuses"].clone();
        }
    }
    assert_eq!(exit, if incomplete { 3 } else { 0 });
    let mut expected = json!({"schema_version":1,"kind":"http11_request_timing",
        "scope":"ipv4_loopback_client_bidirectional","cgroup":scope.0,"remote_tcp_port":port,
        "incomplete":incomplete,"connections":rows,
        "counters":{"admission_failures":0,"invalid_packets":0,"missing_cookie":0,"unanchored_payload_packets":0}});
    if mode == "timing-rolling" {
        expected["timing_window"] = json!({"mode":"rolling", "frames_per_direction":8});
    }
    assert_eq!(report, &expected);
    json!({"exit":exit,"incomplete":incomplete,"cases":results,"zero_counters":true,
        "private_fields_absent":true,"elapsed_bounds_checked":true,"detached":true})
}

#[test]
#[ignore = "Linux root/BPF, Caddy, new GEWY_HTTP_TIMING_OUT directory"]
fn production_http_timing() {
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_TIMING_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
    let mut groups = json!({});
    for mode in [
        "timing-caddy",
        "timing-wire",
        "timing-read-window",
        "timing-spans",
        "timing-length",
        "timing-errors",
        "timing-wait",
        "timing-half",
        "timing-body",
        "timing-body-wait",
        "timing-caddy-cut",
        "timing-upload",
        "timing-upload-half",
        "timing-upload-wait",
        "timing-upload-caddy",
        "timing-reuse-idle",
        "timing-reuse-wait",
        "timing-reuse-upload",
        "timing-reuse-response",
        "timing-reuse-recovered",
        "frame-limit-8",
        "frame-limit-9",
        "frame-limit-10",
    ] {
        groups[mode] = run_case(&product, &scope, &out.join(mode), mode, Observation::Timing);
    }
    // Measured durations vary; keep them outside the normalized regression summary.
    for (mode, file) in [
        ("timing-aggregate", "aggregate.json"),
        ("timing-groups", "groups.json"),
        ("timing-attribution", "attribution.json"),
    ] {
        let aggregate = run_case(&product, &scope, &out.join(mode), mode, Observation::Timing);
        fs::write(
            out.join(file),
            serde_json::to_vec_pretty(&aggregate).unwrap(),
        )
        .unwrap();
    }
    let summary = json!({"schema_version":1,"arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "caddy_version":command_version(Path::new(CADDY),"version"),
        "caddy_sha256":hash(&fs::read(CADDY).unwrap()),
        "product":{"version":product.checked_version(),"cli_sha256":hash(&fs::read(&product.cli).unwrap())},
        "cases":groups});
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}
