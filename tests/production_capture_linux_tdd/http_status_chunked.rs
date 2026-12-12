//! Independent Caddy client and exact wire controls for chunked response boundaries.
use super::*;

pub(super) fn body() -> String {
    format!("{RESPONSE_BODY}\r\nContent-Length: 0\r\n\r\n").repeat(128)
}

const TRAILER: &[u8] = b"X-End: private-trailer-631\r\n";

pub(super) fn accept_request(listener: &TcpListener) -> (TcpStream, String) {
    listener.set_nonblocking(true).unwrap();
    let mut accepted = None;
    until(|| {
        accepted = listener.accept().ok();
        accepted.is_some()
    });
    let mut stream = accepted.unwrap().0;
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let headers = read_header(&mut stream);
    (stream, headers)
}

pub(super) fn accept_post(listener: &TcpListener, partial: bool) -> TcpStream {
    let (mut stream, headers) = accept_request(listener);
    let length = if partial { 16384 } else { REQUEST_BODY.len() };
    assert!(headers.starts_with("POST "));
    assert!(
        headers
            .lines()
            .any(|h| h.eq_ignore_ascii_case(&format!("content-length: {length}")))
    );
    let mut posted = [0; REQUEST_BODY.len()];
    stream.read_exact(&mut posted).unwrap();
    assert!(posted == REQUEST_BODY.as_bytes());
    stream
}

// Caddy must flush the first chunk to the client before the upstream sends
// the second. TCP write boundaries alone are not evidence of distinct chunks.
pub(super) fn serve_stream(mut stream: TcpStream, dir: &Path) {
    write!(stream, "HTTP/1.1 203 Non-Authoritative Information\r\nX-Lab: {RESPONSE_HEADER}\r\nTransfer-Encoding: chunked\r\nTrailer: X-End\r\nConnection: close\r\n\r\n").unwrap();
    let payload = body();
    let (first, second) = payload.split_at(payload.len() / 2);
    write!(stream, "{:X}\r\n{first}\r\n", first.len()).unwrap();
    until(|| dir.join("first-chunk").is_file());
    write!(stream, "{:x}\r\n{second}\r\n0\r\n", second.len()).unwrap();
    stream.write_all(TRAILER).unwrap();
    stream.write_all(b"\r\n").unwrap();
}

// Consume the wire framing independently before making the next request.
pub(super) fn read_body(stream: &mut TcpStream, streaming: Option<&Path>) -> usize {
    let expected = body();
    let mut data = vec![0; expected.len()];
    let mut offset = 0;
    let mut chunks = 0;
    loop {
        let mut line = Vec::new();
        while !line.ends_with(b"\r\n") {
            assert!(line.len() < 18);
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            line.push(byte[0]);
        }
        let digits = &line[..line.len() - 2];
        assert!(!digits.is_empty() && digits.iter().all(u8::is_ascii_hexdigit));
        let size = usize::from_str_radix(std::str::from_utf8(digits).unwrap(), 16).unwrap();
        assert!(size <= data.len() - offset);
        stream.read_exact(&mut data[offset..offset + size]).unwrap();
        if size == 0 && streaming.is_some() {
            let mut trailer = [0; TRAILER.len()];
            stream.read_exact(&mut trailer).unwrap();
            assert!(trailer == TRAILER);
        }
        let mut crlf = [0; 2];
        stream.read_exact(&mut crlf).unwrap();
        assert_eq!(&crlf, b"\r\n");
        if size == 0 {
            assert_eq!(offset, expected.len());
            assert!(data == expected.as_bytes());
            return chunks;
        }
        chunks += 1;
        offset += size;
        if let Some(dir) = streaming
            && chunks == 1
        {
            fs::write(dir.join("first-chunk"), []).unwrap();
        }
    }
}

const SPLIT: &str = concat!(
    "HTTP/1.1 103 Early Hints\r\n\r\n",
    "HTTP/1.1 200 OK\r\nTransfer-Encoding:\tChUnKeD \r\nTrailer: X-End\r\n\r\n",
    "28 ; foo = \"private-ext-725;\\\"\";flag\r\n",
    "HTTP/1.1 599 Fake\r\nContent-Length: 0\r\n\r\n\r\n",
    "A;id=token\r\n\0\r\n0\r\n\r\nXY\r\n",
    "000;end\r\nX-End: private-trailer-631\r\n\r\n",
    "HTTP/1.1 404 Missing\r\nContent-Length: 0\r\n\r\n",
);

pub(super) fn cuts(name: &str) -> &'static [usize] {
    // The peer cannot send byte N+1 until the client acknowledges byte N.
    static CUTS: std::sync::LazyLock<Vec<usize>> =
        std::sync::LazyLock::new(|| (1..SPLIT.len()).collect());
    if name == "bytewise" { &CUTS } else { &[] }
}

macro_rules! chunk {
    ($tail:literal) => {
        concat!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            $tail
        )
    };
}

pub(super) fn responses(mode: &str) -> &'static [Response] {
    use End::{Fin, Reset};
    match mode {
        "chunked" => &[
            ("bytewise", SPLIT, None, Fin),
            (
                "coalesced",
                concat!(
                    "HTTP/1.1 304 Not Modified\r\nTransfer-Encoding: chunked\r\n\r\n",
                    chunk!("b\r\nhello world\r\n0\r\n\r\n"),
                    chunk!("0\r\n\r\n"),
                    "HTTP/1.1 204 No Content\r\n\r\n"
                ),
                None,
                Fin,
            ),
        ],
        "chunk-errors" => &[
            ("size-cut", chunk!("1a"), None, Fin),
            ("body-cut", chunk!("4\r\nxy"), None, Reset),
            ("no-zero", chunk!("1\r\nx\r\n"), None, Fin),
            (
                "trailer-cut",
                chunk!("0\r\nX-End: private-trailer-631\r\n"),
                None,
                Fin,
            ),
            (
                "final-lf-cut",
                concat!("HTTP/1.1 204 OK\r\n\r\n", chunk!("0\r\n\r")),
                None,
                Fin,
            ),
            ("invalid-hex", chunk!("1g\r\nx\r\n0\r\n\r\n"), None, Fin),
            ("empty-size", chunk!("\r\n\r\n"), None, Fin),
            (
                "broken-extension",
                chunk!("1;f=\"cut\r\nx\r\n0\r\n\r\n"),
                None,
                Fin,
            ),
            (
                "bad-separator",
                chunk!("1\r\nxx\r\n0\r\n\r\nHTTP/1.1 204 Fake\r\n\r\n"),
                None,
                Fin,
            ),
            (
                "trailer-length",
                chunk!("0\r\nContent-Length: 0\r\n\r\n"),
                None,
                Fin,
            ),
            (
                "trailer-coding",
                chunk!("0\r\nTransfer-Encoding: chunked\r\n\r\n"),
                None,
                Fin,
            ),
            (
                "length-after-te",
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 0\r\n\r\n",
                None,
                Fin,
            ),
            (
                "coding-list",
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n",
                None,
                Fin,
            ),
            (
                "coding-suffix",
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunkedx\r\n\r\n",
                None,
                Fin,
            ),
            (
                "duplicate-te",
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n",
                None,
                Fin,
            ),
            ("oversize-chunk", chunk!("1000001\r\n"), None, Fin),
            ("oversize-total", chunk!("1\r\nx\r\n1000000\r\n"), None, Fin),
            ("fresh-chunked", chunk!("2\r\nok\r\n0\r\n\r\n"), None, Fin),
        ],
        _ => panic!("unknown peer: {mode}"),
    }
}

pub(super) fn expected(name: &str) -> (&'static str, &'static [u16]) {
    match name {
        "bytewise" => ("framed", &[103, 200, 404]),
        "coalesced" => ("framed", &[304, 200, 200, 204]),
        "size-cut" | "body-cut" | "no-zero" | "trailer-cut" => ("partial_response", &[]),
        "final-lf-cut" => ("partial_response", &[204]),
        "invalid-hex" | "empty-size" | "broken-extension" | "bad-separator" | "trailer-length"
        | "trailer-coding" | "duplicate-te" => ("malformed_frame", &[]),
        "length-after-te" | "coding-list" | "coding-suffix" => ("unsupported_framing", &[]),
        "oversize-chunk" | "oversize-total" => ("limit_reached", &[]),
        "fresh-chunked" => ("framed", &[200]),
        _ => panic!("missing chunk expectation: {name}"),
    }
}
