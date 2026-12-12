//! Independent HTTP body witnesses for the sequence and timing observers.
use super::*;

// Independent byte counts from the controlled wire fragments, not parser state.
pub(super) fn expected_progress(name: &str) -> Option<Value> {
    let fixed = |n, left| json!({"framing":"content_length","phase":"data","observed_bytes":n,"remaining_bytes":left});
    let data = |n, left| json!({"framing":"chunked","phase":"data","observed_bytes":n,"chunk_remaining_bytes":left});
    let chunk = |phase: &str, n| json!({"framing":"chunked","phase":phase,"observed_bytes":n});
    Some(match name {
        "cut-in-body" => fixed(5, 75),
        "short-second" => fixed(3, 2),
        "cut-length" | "upload-overlap" => fixed(3, 5),
        "size-cut" => chunk("chunk_size", 0),
        "no-zero" => chunk("chunk_size", 1),
        "missing-zero" => chunk("chunk_size", 2),
        "body-cut" | "truncated" => data(2, 2),
        "trailer-cut" | "final-lf-cut" => chunk("trailers", 0),
        "reset" | "client-fin-only" => json!({"framing":"close_delimited","phase":"awaiting_fin",
            "observed_bytes":b"HTTP/1.1 599 private-content-612\r\nContent-Length: 0\r\n\r\n".len()}),
        "proxy-cut" | "reuse-response" | "fixed-fin" | "fixed-client-reset"
        | "fixed-server-reset" => fixed(5, 4),
        "chunk-fin" | "chunk-client-reset" | "chunk-server-reset" | "chunk-wait" => data(5, 4),
        "chunk-delimiter" => chunk("chunk_delimiter", 3),
        "chunk-extension" => chunk("chunk_size", 3),
        "chunk-trailers" => chunk("trailers", 3),
        _ => return None,
    })
}

pub(super) fn send_proxy_prefix(stream: &mut TcpStream, dir: &Path) {
    write!(stream, "HTTP/1.1 203 Partial upstream\r\nX-Lab: {RESPONSE_HEADER}\r\nContent-Length: 9\r\nConnection: close\r\n\r\nabcde").unwrap();
    // Do not close until the downstream client, not just Caddy, has the prefix.
    until(|| dir.join("proxy-prefix").is_file());
}

pub(super) fn read_proxy_prefix(stream: &mut TcpStream, dir: &Path) {
    let header = read_header(stream);
    assert!(header.starts_with("HTTP/1.1 203 "));
    assert!(
        header
            .lines()
            .any(|line| line.eq_ignore_ascii_case("content-length: 9"))
    );
    assert!(
        !header
            .lines()
            .any(|line| line.to_ascii_lowercase().starts_with("transfer-encoding:"))
    );
    assert!(header.contains(RESPONSE_HEADER));
    let mut prefix = [0; 5];
    stream.read_exact(&mut prefix).unwrap();
    assert_eq!(&prefix, b"abcde");
    fs::write(dir.join("proxy-prefix"), []).unwrap();
}
