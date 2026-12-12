//! The sequence option is a source feature, not part of the pinned CI #108 packages.
use super::*;

const OVERFLOW: [u16; 33] = {
    let mut codes = [200; 33];
    codes[31] = 404;
    codes[32] = 503;
    codes
};
pub(super) const CAPACITY: &[Sequence] = &[
    ("exactly-32", &[200; 32]),
    ("overflow", &OVERFLOW),
    ("fresh-after-limit", &[503, 200]),
];

pub(super) fn cuts(name: &str) -> &'static [usize] {
    match name {
        // Wait for the client at each cut, including inside the decimal length.
        "split" => &[7, 24, 34, 62, 89],
        "split-transfer" => &[29],
        _ => chunked::cuts(name),
    }
}

pub(super) fn responses(mode: &str) -> &'static [Response] {
    use End::Fin;
    match mode {
        "framing" => &[
            (
                "split",
                concat!(
                    "HTTP/1.1 200 OK\r\ncOnTeNt-LeNgTh:\t40 \t\r\n\r\n",
                    "HTTP/1.1 599 Fake\r\nContent-Length: 0\r\n\r\n",
                    "HTTP/1.1 204 No Content\r\n\r\n"
                ),
                None,
                Fin,
            ),
            (
                "bodyless",
                concat!(
                    "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\n\r\n",
                    "HTTP/1.1 304 Not Modified\r\nContent-Length: 4321\r\n\r\n",
                    "HTTP/1.1 200 OK\r\nX-Content-Length: 9\r\nContent-Length: 0\r\n\r\n"
                ),
                None,
                Fin,
            ),
        ],
        "boundaries" => &[
            (
                "only-interim",
                "HTTP/1.1 103 Early Hints\r\n\r\n",
                None,
                Fin,
            ),
            (
                "short-second",
                "HTTP/1.1 204 OK\r\n\r\nHTTP/1.1 500 Error\r\nContent-Length: 5\r\n\r\ncut",
                None,
                Fin,
            ),
            ("partial-line", "HTTP/1.1 204 OK\r\n\r\nHT", None, Fin),
            (
                "close-delimited",
                "HTTP/1.1 200 OK\r\n\r\nHTTP/1.1 204 Fake\r\n\r\n",
                None,
                Fin,
            ),
            (
                "upgrade",
                "HTTP/1.1 101 Switching Protocols\r\n\r\nHTTP/1.1 204 Fake\r\n\r\n",
                None,
                Fin,
            ),
            (
                "split-transfer",
                "HTTP/1.1 200 OK\r\nTrAnSfeR-EnCoDiNg: chunked\r\n\r\n0\r\n\r\n",
                None,
                Fin,
            ),
            (
                "both-lengths",
                "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n",
                None,
                Fin,
            ),
            (
                "duplicate",
                "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nCONTENT-LENGTH: 0\r\n\r\n",
                None,
                Fin,
            ),
            (
                "bad-length",
                "HTTP/1.1 200 OK\r\nContent-Length: 0 1\r\n\r\n",
                None,
                Fin,
            ),
            (
                "bad-name",
                "HTTP/1.1 200 OK\r\nContent-Length : 0\r\n\r\n",
                None,
                Fin,
            ),
            (
                "too-large",
                "HTTP/1.1 200 OK\r\nContent-Length: 16777217\r\n\r\n",
                None,
                Fin,
            ),
            (
                "fresh",
                "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n",
                None,
                Fin,
            ),
        ],
        _ => chunked::responses(mode),
    }
}

pub(super) fn compare_row(mode: &str, index: usize, client: &Value, row: &Value) -> Value {
    let name = client["name"].as_str().unwrap();
    let sequences = caddy_sequences(mode);
    let (outcome, statuses): (&str, &[u16]) = if !sequences.is_empty() {
        let (expected_name, codes) = sequences[index];
        assert_eq!(name, expected_name);
        assert_eq!(client["client_statuses"], json!(codes));
        if name == "overflow" {
            ("limit_reached", &codes[..32])
        } else {
            ("framed", codes)
        }
    } else {
        assert_eq!(name, super::responses(mode)[index].0);
        match name {
            "interim" => ("framed", &[103, 503]),
            "fresh-after-eof" => ("framed", &[201]),
            "empty" | "cut-after-prefix" | "reset-after-prefix" | "cut-in-body"
            | "cut-before-space" | "reset-before-space" => ("partial_response", &[]),
            "split" => ("framed", &[200, 204]),
            "bodyless" => ("framed", &[100, 103, 304, 200]),
            "only-interim" => ("awaiting_final", &[103]),
            "short-second" | "partial-line" => ("partial_response", &[204]),
            "split-transfer" => ("framed", &[200]),
            "close-delimited" => ("close_delimited", &[200]),
            "upgrade" | "both-lengths" => ("unsupported_framing", &[]),
            "duplicate" | "bad-length" | "bad-name" => ("malformed_frame", &[]),
            "too-large" => ("limit_reached", &[]),
            "fresh" => ("framed", &[202]),
            _ => chunked::expected(name),
        }
    };
    let segments = row["server_payload_segments"].as_u64().unwrap();
    assert_eq!(segments == 0, name == "empty");
    if !cuts(name).is_empty() {
        assert!(segments > cuts(name).len() as u64);
    }
    assert_eq!(row["outcome"], outcome, "{name}");
    assert_eq!(row["statuses"], json!(statuses), "{name}");
    let mut expected = json!({
        "socket_cookie":client["socket_cookie"], "local_port":client["local_port"],
        "outcome":outcome, "statuses":statuses, "server_payload_segments":segments,
    });
    let mut summary = json!({"outcome":outcome, "statuses":statuses});
    if let Some(progress) = expected_progress(name) {
        expected["body_progress"] = progress.clone();
        summary["body_progress"] = progress;
    }
    assert!(row == &expected, "unexpected fields or port for {name}");
    if !sequences.is_empty() {
        summary["client_statuses"] = client["client_statuses"].clone();
        if mode == "caddy-chunked" {
            let chunks = client["client_data_chunks"].as_array().unwrap();
            assert_eq!(chunks.len(), statuses.len());
            for (count, &code) in chunks.iter().zip(statuses) {
                assert_eq!(count.as_u64().unwrap() > 0, matches!(code, 202 | 203));
                if code == 203 {
                    assert!(count.as_u64().unwrap() >= 2);
                    summary["client_trailer_verified"] = json!(true);
                }
            }
            summary["client_data_chunks"] = client["client_data_chunks"].clone();
        }
    } else {
        summary["close"] = client["close"].clone();
        summary["client_bytes"] = client["client_bytes"].clone();
        if !cuts(name).is_empty() {
            summary["confirmed_splits"] = json!(cuts(name).len());
        }
    }
    summary
}

#[test]
#[ignore = "Linux root/BPF, Caddy, new GEWY_HTTP_SEQUENCE_OUT directory"]
fn production_http_sequence() {
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_SEQUENCE_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
    let mut cases = json!({});
    for (key, observation, modes) in [
        (
            "default",
            Observation::Prefix,
            &["caddy", "prefix", "incomplete"][..],
        ),
        (
            "sequence",
            Observation::Sequence,
            &[
                "caddy",
                "prefix",
                "incomplete",
                "framing",
                "boundaries",
                "capacity",
                "caddy-chunked",
                "chunked",
                "chunk-errors",
            ][..],
        ),
    ] {
        for mode in modes {
            let dir = out.join(format!("{key}-{mode}"));
            cases[key][*mode] = run_case(&product, &scope, &dir, mode, observation);
        }
    }
    let summary = json!({"schema_version":1,"arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "caddy_version":command_version(Path::new(CADDY),"version"),
        "caddy_sha256":hash(&fs::read(CADDY).unwrap()),
        "product":{"version":product.checked_version(),"cli_sha256":hash(&fs::read(&product.cli).unwrap())},
        "cases":cases});
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}
