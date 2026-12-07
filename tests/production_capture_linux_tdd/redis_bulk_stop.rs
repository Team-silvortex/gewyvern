use super::*;
use socket2::{Domain, Protocol, SockRef, Socket, Type};
use std::os::fd::AsRawFd;
use tx::exchange;

const KEY: &[u8] = b"private-bulk-stop-key";
const PATTERN: &[u8] = b"private-bulk-stop-value\0\xff\r\n-ERR decoy\r\n";
const BYTES: usize = 1024 * 1024;

fn body() -> Vec<u8> {
    PATTERN.iter().copied().cycle().take(BYTES).collect()
}

pub(super) fn seed(outside: &mut TcpStream, token: &str) {
    exchange(outside, &command(&[b"AUTH", token.as_bytes()]), b"+OK\r\n");
    exchange(outside, &command(&[b"SET", KEY, &body()]), b"+OK\r\n");
}

fn unread(sock: &TcpStream) -> usize {
    let mut n: libc::c_int = 0;
    // SAFETY: FIONREAD writes one int; the borrowed socket stays open for the call.
    assert_eq!(
        unsafe { libc::ioctl(sock.as_raw_fd(), libc::FIONREAD, &mut n) },
        0
    );
    n.try_into().unwrap()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cut {
    MidBody,
    TrailerQueued,
    Consumed,
}

impl Cut {
    pub(super) fn named(s: &str) -> Option<Self> {
        match s {
            "timing_bulk_mid_body" => Some(Self::MidBody),
            "timing_bulk_trailer_queued" => Some(Self::TrailerQueued),
            "timing_bulk_consumed" => Some(Self::Consumed),
            _ => None,
        }
    }

    pub(super) fn client(self, port: u16, token: &str, dir: &Path) {
        let addr = std::net::SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).unwrap();
        // Bound the advertised window before the handshake, not after the GET.
        socket.set_recv_buffer_size(8192).unwrap();
        socket.connect(&addr.into()).unwrap();
        let mut reader = TcpStream::from(socket);
        let mut sibling = TcpStream::connect(addr).unwrap();
        for s in [&reader, &sibling] {
            s.set_nodelay(true).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        }
        let auth = command(&[b"AUTH", token.as_bytes()]);
        let ping = command(&[b"PING"]);
        exchange(&mut reader, &auth, b"+OK\r\n");
        let expected = body();
        exchange(
            &mut reader,
            &command(&[b"GET", KEY]),
            format!("${BYTES}\r\n").as_bytes(),
        );
        let taken = if self == Self::MidBody {
            BYTES / 2
        } else {
            BYTES
        };
        exchange(&mut reader, &[], &expected[..taken]);
        if self == Self::Consumed {
            exchange(&mut reader, &[], b"\r\n");
        } else if self == Self::TrailerQueued {
            until(|| unread(&reader) == 2);
            let mut tail = [0; 2];
            assert_eq!(reader.peek(&mut tail).unwrap(), 2);
            assert_eq!(tail, *b"\r\n");
        }
        exchange(&mut sibling, &auth, b"+OK\r\n");
        exchange(&mut sibling, &ping, b"+PONG\r\n");
        let before = unread(&reader);
        fs::write(dir.join("paused"), []).unwrap();
        until(|| dir.join("detached").is_file());
        let after = unread(&reader);
        match self {
            Self::MidBody => assert!(
                before <= after && after < BYTES - taken,
                "tail already delivered"
            ),
            Self::TrailerQueued => assert_eq!((before, after), (2, 2)),
            Self::Consumed => assert_eq!((before, after), (0, 0)),
        }
        exchange(&mut reader, &[], &expected[taken..]);
        if self != Self::Consumed {
            exchange(&mut reader, &[], b"\r\n");
        }
        for s in [&mut reader, &mut sibling] {
            exchange(s, &ping, b"+PONG\r\n");
        }
        fs::write(dir.join("client.json"), serde_json::to_vec(&json!({
            "reader_port":reader.local_addr().unwrap().port(), "sibling_port":sibling.local_addr().unwrap().port(),
            "receive_buffer":SockRef::from(&reader).recv_buffer_size().unwrap(), "body_read_before_stop":taken,
            "queued_at_pause":before, "queued_after_detach":after
        })).unwrap()).unwrap();
    }

    pub(super) fn finish(
        self,
        dir: &Path,
        scope: &Scope,
        capture: &mut Process,
        worker: &mut Process,
        token: &str,
    ) {
        until(|| dir.join("paused").is_file());
        signal(capture, libc::SIGTERM);
        let status = wait(capture, 10);
        detached(scope);
        let path = dir.join("report.json");
        let frozen = fs::read(&path).unwrap();
        fs::write(dir.join("detached"), []).unwrap();
        assert!(wait(worker, 15).success());
        assert_eq!(fs::read(path).unwrap(), frozen);
        let client: Value =
            serde_json::from_slice(&fs::read(dir.join("client.json")).unwrap()).unwrap();
        let r: Value = serde_json::from_slice(&frozen).unwrap();
        let partial = self == Self::MidBody;
        assert_eq!(status.code(), Some(if partial { 3 } else { 0 }), "{r}");
        assert_eq!(r["incomplete"], partial);
        assert_eq!(
            r["counters"],
            json!({"unanchored_payload_packets":0,"missing_cookie":0,"admission_failures":0,"invalid_packets":0})
        );
        let rows = r["connections"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let [reader, sibling] = ["reader_port", "sibling_port"].map(|p| {
            rows.iter()
                .find(|row| row["local_port"] == client[p])
                .unwrap()
        });
        assert_ne!(reader["socket_cookie"], sibling["socket_cookie"]);
        let simple = json!({"type":"simple_string"});
        assert_eq!(sibling["outcome"], "framed");
        assert_eq!(sibling["replies"], json!([simple, simple]));
        timing::check_samples(sibling, &["AUTH", "PING"]);
        assert!(reader["server_payload_segments"].as_u64().unwrap() > 2);
        if partial {
            assert_eq!(reader["outcome"], "partial_frame");
            assert_eq!(reader["replies"], json!([]));
            assert_eq!(
                reader["timing"],
                json!({"status":"unavailable","reason":"uncertain_stream"})
            );
        } else {
            assert_eq!(reader["outcome"], "framed");
            assert_eq!(
                reader["replies"],
                json!([simple,{"type":"bulk_string","bytes":BYTES}])
            );
            timing::check_samples(reader, &["AUTH", "GET"]);
        }
        let rendered = r.to_string();
        for secret in [token, "private-bulk", "ERR decoy"] {
            assert!(!rendered.contains(secret));
        }
    }
}
