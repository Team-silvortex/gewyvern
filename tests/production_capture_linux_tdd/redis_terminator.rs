use super::*;
use tx::exchange;

const KEY: &[u8] = b"private-terminator-key";
const BINARY_VALUE: &[u8] = b"private-terminator-value\x00\xff\r\n-ERR decoy\r\n";

pub(super) struct Fixture(&'static [u8]);

fn configure(s: &TcpStream) {
    s.set_nodelay(true).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
}

// No general-purpose proxy: accept only the next fixture request, forward it
// unchanged and take the actual (bounded, byte-checked) reply from Redis.
fn roundtrip(
    client: &mut TcpStream,
    redis: &mut TcpStream,
    request: &[u8],
    expected: &[u8],
) -> Vec<u8> {
    let mut observed = vec![0; request.len()];
    client.read_exact(&mut observed).unwrap();
    assert!(observed == request, "unexpected fixture request");
    redis.write_all(&observed).unwrap();
    observed.resize(expected.len(), 0);
    redis.read_exact(&mut observed).unwrap();
    assert!(observed == expected, "unexpected Redis reply");
    observed
}

fn ping(client: &mut TcpStream, redis: &mut TcpStream) {
    let reply = roundtrip(client, redis, &command(&[b"PING"]), b"+PONG\r\n");
    client.write_all(&reply).unwrap();
}

impl Fixture {
    pub(super) fn named(case: &str) -> Option<Self> {
        match case {
            "timing_terminator_binary" => Some(Self(BINARY_VALUE)),
            "timing_terminator_empty" => Some(Self(b"")),
            _ => None,
        }
    }

    pub(super) fn client(&self, connect: impl Fn() -> TcpStream, dir: &Path) {
        let wire = bulk(self.0);
        let prefix = &wire[..wire.len() - 2];
        let mut sockets = Vec::new();
        for cut in 0..=2 {
            let mut s = connect();
            configure(&s);
            exchange(&mut s, &command(&[b"GET", KEY]), prefix);
            fs::write(dir.join(format!("body-{cut}")), []).unwrap();
            if cut >= 1 {
                exchange(&mut s, &[], b"\r");
                fs::write(dir.join(format!("cr-{cut}")), []).unwrap();
            }
            if cut == 2 {
                exchange(&mut s, &[], b"\n");
                exchange(&mut s, &command(&[b"PING"]), b"+PONG\r\n");
            }
            sockets.push(s);
        }
        fs::write(dir.join("checkpoint"), []).unwrap();
        until(|| dir.join("detached").is_file());
        for (cut, mut s) in sockets.into_iter().enumerate() {
            exchange(&mut s, &[], &b"\r\n"[cut..]);
            exchange(&mut s, &command(&[b"PING"]), b"+PONG\r\n");
        }
    }

    pub(super) fn run(
        &self,
        dir: &Path,
        scope: &Scope,
        addr: std::net::SocketAddr,
        token: &str,
        case: &str,
    ) {
        let backend = || {
            let mut s = TcpStream::connect(addr).unwrap();
            configure(&s);
            exchange(&mut s, &command(&[b"AUTH", token.as_bytes()]), b"+OK\r\n");
            s
        };
        exchange(&mut backend(), &command(&[b"SET", KEY, self.0]), b"+OK\r\n");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut worker = start_client(scope, port, token, case, dir);
        let mut capture = start_observer_for(
            "capture-redis-resp",
            dir,
            scope,
            port,
            &["--request-timing"],
            30,
        );
        fs::write(dir.join("go"), []).unwrap();

        let mut peers = Vec::new();
        let mut ports = Vec::new();
        for cut in 0..=2 {
            let mut accepted = None;
            until(|| match listener.accept() {
                Ok(peer) => {
                    accepted = Some(peer);
                    true
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => false,
                Err(e) => panic!("fixture accept: {e}"),
            });
            let (mut s, peer) = accepted.unwrap();
            configure(&s);
            let mut redis = backend();
            let wire = roundtrip(&mut s, &mut redis, &command(&[b"GET", KEY]), &bulk(self.0));
            let (prefix, tail) = wire.split_at(wire.len() - 2);
            s.write_all(prefix).unwrap();
            until(|| dir.join(format!("body-{cut}")).is_file());
            if cut >= 1 {
                s.write_all(&tail[..1]).unwrap();
                until(|| dir.join(format!("cr-{cut}")).is_file());
            }
            if cut == 2 {
                s.write_all(&tail[1..]).unwrap();
                ping(&mut s, &mut redis);
            }
            ports.push(peer.port());
            peers.push((s, redis, tail[cut..].to_vec()));
        }
        until(|| dir.join("checkpoint").is_file());
        signal(&capture, libc::SIGTERM);
        assert_eq!(wait(&mut capture, 10).code(), Some(3));
        detached(scope);
        let path = dir.join("report.json");
        let frozen = fs::read(&path).unwrap();
        fs::write(dir.join("detached"), []).unwrap();
        for (mut s, mut redis, suffix) in peers {
            s.write_all(&suffix).unwrap();
            ping(&mut s, &mut redis);
        }
        assert!(wait(&mut worker, 10).success());
        assert_eq!(fs::read(path).unwrap(), frozen);
        fs::write(
            dir.join("cut-ports.json"),
            serde_json::to_vec(&ports).unwrap(),
        )
        .unwrap();
        let r: Value = serde_json::from_slice(&frozen).unwrap();
        assert_eq!(r["incomplete"], true);
        assert_eq!(
            r["counters"],
            json!({"unanchored_payload_packets":0,"missing_cookie":0,"admission_failures":0,"invalid_packets":0})
        );
        let rows = r["connections"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        for (cut, port) in ports.iter().enumerate() {
            let row = rows.iter().find(|r| r["local_port"] == *port).unwrap();
            if cut < 2 {
                assert_eq!(row["outcome"], "partial_frame");
                assert_eq!(row["replies"], json!([]));
                assert_eq!(
                    row["timing"],
                    json!({"status":"unavailable","reason":"uncertain_stream"})
                );
            } else {
                assert_eq!(row["outcome"], "framed");
                assert_eq!(
                    row["replies"],
                    json!([{"type":"bulk_string","bytes":self.0.len()},{"type":"simple_string"}])
                );
                timing::check_samples(row, &["GET", "PING"]);
            }
        }
        let rendered = r.to_string();
        for private in [token, "private-terminator", "ERR decoy"] {
            assert!(!rendered.contains(private));
        }
    }
}
