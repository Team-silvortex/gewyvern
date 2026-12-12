//! Client body boundaries; an unfinished request is not a timed transaction.
use super::*;

const FIXED: &str =
    "PUT / HTTP/1.1\r\nHost: localhost\r\nExpect: 100-continue\r\nContent-Length: 9\r\n\r\nabcde";
const CHUNKS: &str = "PATCH / HTTP/1.1\r\nHost: localhost\r\nExpect: 100-continue\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc";

pub(super) fn chunk_prefix() -> String {
    format!("{CHUNKS}\r\n6\r\nde")
}

pub(super) fn proxy_prefix() -> String {
    // Enough bytes to flush the proxy's upstream write buffer.
    format!(
        "POST /{PATH_MARKER}/203 HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nContent-Length: 16384\r\n\r\n{REQUEST_BODY}{}",
        "a".repeat(8192 - REQUEST_BODY.len())
    )
}

pub(super) fn cases(mode: &str) -> Vec<Case> {
    let cut = |name, wire: &str| Case {
        name,
        requests: format!("{GET}{wire}"),
        replies: format!("{NO_CONTENT}{CONTINUE}{HINTS}"),
        outcome: "partial_request",
        expected: json!([["GET", [], 204]]),
    };
    match mode {
        "timing-upload" => vec![
            cut("upload-fixed-fin", FIXED),
            cut("upload-fixed-server-reset", FIXED),
            cut("upload-fixed-client-reset", FIXED),
            cut("upload-chunk-fin", &chunk_prefix()),
            cut("upload-chunk-server-reset", &chunk_prefix()),
            cut("upload-chunk-client-reset", &chunk_prefix()),
            cut("upload-delimiter", &format!("{CHUNKS}\r")),
            cut(
                "upload-extension",
                &format!("{CHUNKS}\r\n9;ext=\"private-ext-725"),
            ),
            cut(
                "upload-trailers",
                &format!("{CHUNKS}\r\n0\r\nX-End: private-trailer-631\r\n"),
            ),
            Case {
                replies: format!(
                    "{NO_CONTENT}{CONTINUE}HTTP/1.1 413 Too Large\r\nContent-Length: 0\r\n\r\n"
                ),
                outcome: "unmatched_response",
                ..cut("upload-reject", FIXED)
            },
            Case {
                replies: "HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\ncut".into(),
                expected: json!([["GET", [], null]]),
                ..cut("upload-overlap", FIXED)
            },
        ],
        "timing-upload-half" => vec![cut("upload-half", FIXED)],
        "timing-upload-wait" => vec![cut("upload-wait", &chunk_prefix())],
        "timing-upload-caddy" => vec![Case {
            name: "upload-proxy",
            requests: proxy_prefix(),
            replies: String::new(),
            outcome: "partial_request",
            expected: json!([]),
        }],
        _ => unreachable!(),
    }
}

pub(super) fn expected(name: &str) -> Option<Value> {
    let fixed = |method, interim: &[u16], n, left| {
        json!({
            "method":method,"interim_statuses":interim,"framing":"content_length",
            "phase":"data","observed_bytes":n,"remaining_bytes":left
        })
    };
    let chunk = |phase| {
        json!({
            "method":"PATCH","interim_statuses":[100,103],"framing":"chunked",
            "phase":phase,"observed_bytes":3
        })
    };
    Some(match name {
        "rolling-upload" => fixed("POST", &[100], 2, 2),
        "incomplete-upload" => fixed("POST", &[], 2, 2),
        "upload-proxy" | "reuse-upload" => fixed("POST", &[], 8192, 8192),
        "upload-reject" => fixed("PUT", &[100], 5, 4),
        "upload-overlap" => fixed("PUT", &[], 5, 4),
        "upload-fixed-fin"
        | "upload-fixed-server-reset"
        | "upload-fixed-client-reset"
        | "upload-half" => fixed("PUT", &[100, 103], 5, 4),
        "upload-chunk-fin"
        | "upload-chunk-server-reset"
        | "upload-chunk-client-reset"
        | "upload-wait" => json!({
            "method":"PATCH","interim_statuses":[100,103],"framing":"chunked",
            "phase":"data","observed_bytes":5,"chunk_remaining_bytes":4
        }),
        "upload-delimiter" => chunk("chunk_delimiter"),
        "upload-extension" => chunk("chunk_size"),
        "upload-trailers" => chunk("trailers"),
        _ => return None,
    })
}
