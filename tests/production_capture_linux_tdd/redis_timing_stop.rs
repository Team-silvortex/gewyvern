use super::*;
use tx::exchange;

const KEY: &[u8] = b"private-pending-list";
const VALUE: &[u8] = b"private-wake-value\0\xff";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Signal,
    Deadline,
    Replied,
}

pub(super) fn client(connect: impl Fn() -> TcpStream, token: &str, dir: &Path) {
    let (mut waiter, mut sibling) = (connect(), connect());
    for sock in [&waiter, &sibling] {
        sock.set_nodelay(true).unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        sock.set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
    }
    let ports = [&waiter, &sibling].map(|s| s.local_addr().unwrap().port());
    let auth = command(&[b"AUTH", token.as_bytes()]);
    let ping = command(&[b"PING"]);
    exchange(&mut waiter, &auth, b"+OK\r\n");
    exchange(&mut waiter, &ping, b"+PONG\r\n");
    waiter.write_all(&command(&[b"BLPOP", KEY, b"0"])).unwrap();
    exchange(&mut sibling, &auth, b"+OK\r\n");
    exchange(
        &mut sibling,
        &command(&[b"GET", b"private-pending-absent"]),
        b"$-1\r\n",
    );
    fs::write(dir.join("ports.json"), serde_json::to_vec(&ports).unwrap()).unwrap();
    fs::write(dir.join("requests-sent"), []).unwrap();

    exchange(&mut waiter, &[], &command(&[KEY, VALUE]));
    fs::write(dir.join("pop-received"), []).unwrap();
    until(|| dir.join("detached").is_file());
    exchange(&mut waiter, &ping, b"+PONG\r\n");
    exchange(&mut sibling, &ping, b"+PONG\r\n");
}

impl Case {
    pub(super) fn named(name: &str) -> Option<Self> {
        match name {
            "timing_pending_signal" => Some(Self::Signal),
            "timing_pending_deadline" => Some(Self::Deadline),
            "timing_replied_before_signal" => Some(Self::Replied),
            _ => None,
        }
    }

    pub(super) fn finish(
        self,
        dir: &Path,
        scope: &Scope,
        capture: &mut Process,
        worker: &mut Process,
        outside: &mut TcpStream,
        token: &str,
    ) {
        exchange(outside, &command(&[b"AUTH", token.as_bytes()]), b"+OK\r\n");
        until(|| dir.join("requests-sent").is_file());
        let ports: [u16; 2] =
            serde_json::from_slice(&fs::read(dir.join("ports.json")).unwrap()).unwrap();
        let identity = format!("addr=127.0.0.1:{}", ports[0]);
        let blocked = |s: &mut TcpStream| blocking_list::listed_as_blocked(s, "blpop", &identity);
        let release = |s: &mut TcpStream| exchange(s, &command(&[b"RPUSH", KEY, VALUE]), b":1\r\n");
        until(|| blocked(outside));
        assert!(capture.0.try_wait().unwrap().is_none());
        if self == Self::Replied {
            release(outside);
            until(|| dir.join("pop-received").is_file());
        }
        if self != Self::Deadline {
            signal(capture, libc::SIGTERM);
        }
        assert_eq!(wait(capture, 10).code(), Some(0));
        detached(scope);
        let path = dir.join("report.json");
        let frozen = fs::read(&path).unwrap();
        let report: Value = serde_json::from_slice(&frozen).unwrap();
        self.check(&report, ports);
        assert!(!report.to_string().contains(token));
        if self != Self::Replied {
            assert!(
                blocked(outside),
                "detaching must not cancel the Redis request"
            );
            release(outside);
        }
        fs::write(dir.join("detached"), []).unwrap();
        assert!(wait(worker, 10).success());
        assert_eq!(fs::read(path).unwrap(), frozen);
    }

    fn check(self, report: &Value, ports: [u16; 2]) {
        assert_eq!(report["incomplete"], false);
        assert_eq!(
            report["counters"],
            json!({"unanchored_payload_packets":0,"missing_cookie":0,"admission_failures":0,"invalid_packets":0})
        );
        assert!(!report.to_string().contains("private-"));
        let rows = report["connections"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let [waiter, sibling] =
            ports.map(|port| rows.iter().find(|r| r["local_port"] == port).unwrap());
        assert_ne!(waiter["socket_cookie"], sibling["socket_cookie"]);
        let simple = json!({"type":"simple_string"});
        assert_eq!(sibling["outcome"], "framed");
        assert_eq!(sibling["replies"], json!([simple,{"type":"null_bulk"}]));
        timing::check_samples(sibling, &["AUTH", "GET"]);
        assert_eq!(waiter["outcome"], "framed");
        if self == Self::Replied {
            assert_eq!(
                waiter["replies"],
                json!([simple,simple,{"type":"array","elements":2,"error_frames":0}])
            );
            timing::check_samples(waiter, &["AUTH", "PING", "BLPOP"]);
        } else {
            assert_eq!(waiter["replies"], json!([simple, simple]));
            assert_eq!(
                waiter["timing"],
                json!({"status":"unavailable","reason":"unmatched_frames"})
            );
        }
    }
}
