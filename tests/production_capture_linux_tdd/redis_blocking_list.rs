use super::*;
use std::io::{BufRead, BufReader};
use tx::exchange;

const MISSING: &[u8] = b"private-list-absent";
const TARGET: &[u8] = b"private-list-target";
const WRONG: &[u8] = b"private-list-string";
const NAME: &str = "private-list-waiter";
const VALUE: &[u8] = b"-ERR private-list-body\x00\xff\r\n*-1\r\n";

#[derive(Clone, Copy)]
pub(super) enum End {
    Left,
    Right,
}

impl End {
    pub(super) fn for_case(case: &str) -> Option<Self> {
        match case {
            "blocking_list_left" => Some(Self::Left),
            "blocking_list_right" => Some(Self::Right),
            _ => None,
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Left => "blpop",
            Self::Right => "brpop",
        }
    }

    fn values(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Left => (VALUE, b""),
            Self::Right => (b"", VALUE),
        }
    }

    pub(super) fn consumer(self, sock: &mut TcpStream, dir: &Path) {
        let pop = self.verb().as_bytes();
        exchange(
            sock,
            &command(&[b"CLIENT", b"SETNAME", NAME.as_bytes()]),
            b"+OK\r\n",
        );
        let mut timeout = command(&[pop, MISSING, b"0.15"]);
        timeout.extend(command(&[b"PING"]));
        exchange(sock, &timeout, b"*-1\r\n+PONG\r\n");

        let mut pipeline = command(&[pop, MISSING, TARGET, b"4"]);
        pipeline.extend(command(&[b"LPOP", TARGET]));
        pipeline.extend(command(&[b"LPOP", TARGET]));
        pipeline.extend(command(&[b"LRANGE", TARGET, b"0", b"-1"]));
        pipeline.extend(command(&[pop, WRONG, b"1"]));
        pipeline.extend(command(&[b"PING"]));
        sock.write_all(&pipeline).unwrap();
        fs::write(dir.join("wake-request"), []).unwrap();

        let (popped, remaining) = self.values();
        let mut expected = command(&[TARGET, popped]); // The wake reply contains key and value.
        expected.extend(bulk(remaining));
        expected.extend(b"$-1\r\n*0\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n+PONG\r\n");
        exchange(sock, &[], &expected);
    }

    pub(super) fn writer(self, sock: &mut TcpStream, token: &str, dir: &Path) {
        exchange(sock, &command(&[b"AUTH", token.as_bytes()]), b"+OK\r\n");
        exchange(
            sock,
            &command(&[b"SET", WRONG, b"private-list-not-a-list"]),
            b"+OK\r\n",
        );
        until(|| dir.join("wake-request").is_file());
        let identity = format!("name={NAME}");
        until(|| listed_as_blocked(sock, self.verb(), &identity));
        exchange(sock, &command(&[b"RPUSH", TARGET, VALUE, b""]), b":2\r\n");
    }

    pub(super) fn check(self, report: &Value) {
        let row = &report["connections"][0];
        let simple = json!({"type":"simple_string"});
        assert_eq!(row["outcome"], "framed");
        assert_eq!(
            row["replies"],
            json!([simple, simple, {"type":"null_array"}, simple,
            {"type":"array","elements":2,"error_frames":0},
            {"type":"bulk_string","bytes":self.values().1.len()}, {"type":"null_bulk"},
            {"type":"array","elements":0,"error_frames":0}, {"type":"error"}, simple])
        );
        let rendered = report.to_string();
        for private in ["private-list-", "WRONGTYPE", "Operation against a key"] {
            assert!(
                !rendered.contains(private),
                "private fixture text in report"
            );
        }
    }
}

// Only the out-of-scope writer reads CLIENT LIST; no client records are retained.
pub(super) fn listed_as_blocked(sock: &mut TcpStream, verb: &str, identity: &str) -> bool {
    sock.write_all(&command(&[b"CLIENT", b"LIST"])).unwrap();
    let mut r = BufReader::new(sock);
    let mut header = String::new();
    (&mut r).take(32).read_line(&mut header).unwrap();
    let n: usize = header
        .strip_prefix('$')
        .and_then(|s| s.strip_suffix("\r\n"))
        .expect("expected CLIENT LIST bulk reply")
        .parse()
        .unwrap();
    assert!(n <= 64 * 1024);
    let mut body = vec![0; n];
    r.read_exact(&mut body).unwrap();
    let mut end = [0; 2];
    r.read_exact(&mut end).unwrap();
    assert_eq!(end, *b"\r\n");
    std::str::from_utf8(&body).unwrap().lines().any(|client| {
        let fields = || client.split_ascii_whitespace();
        fields().any(|s| s == identity)
            && fields().any(|s| s.strip_prefix("cmd=") == Some(verb))
            && fields().any(|s| s.strip_prefix("flags=").is_some_and(|f| f.contains('b')))
    })
}
