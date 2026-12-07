use super::http_status::{start_observer, until};
use super::*;
use std::io::{BufRead, BufReader};

const IMAGE: &str = "nats@sha256:558394a23dd3c36f2d3a64b51865fd09908010e80a542cea5e75c2af543ed62a";
const BODY: &[u8] = b"private-payload\0\xff\r\nPONG\r\n";

fn stages(case: &str) -> &'static [&'static [u8]] {
    match case {
        "split" => &[
            b"IN",
            b"FO {}\r\nPING\r\n+OK\r\n-ERR 'private-error'\r\nINFO {}\r\nMS",
            b"G x a 999 5\r",
            b"\n\r\nX",
            b"\0\xff\r",
            b"\nMSG x a 0\r\n\r\nPONG\r\n",
        ],
        "partial-body" => &[b"INFO {}\r\nMSG x 1 8\r\nabc"],
        "partial-lf" => &[b"INFO {}\r\nMSG x 1 0\r\n\r"],
        "partial-after-valid" => &[b"INFO {}\r\nMSG x a 0\r\n\r\nMSG x a 9\r\nshort"],
        "bad-size" => &[b"INFO {}\r\nMSG x a -1\r\n"],
        "limit" => &[b"INFO {}\r\nMSG x a 1048577\r\n"],
        "bad-tail" => &[b"INFO {}\r\nMSG x 1 1\r\nz\rX"],
        "headers" => &[b"INFO {}\r\nHMSG x 1 12 12\r\nNATS/1.0\r\n\r\n\r\n"],
        _ => panic!("unknown control"),
    }
}
fn check_net() {
    let expected = PathBuf::from(std::env::var_os("GEWY_NATS_NET").unwrap());
    assert_ne!(expected, fs::read_link("/proc/1/ns/net").unwrap());
    assert_eq!(expected, fs::read_link("/proc/self/ns/net").unwrap());
}
fn bounded(s: &TcpStream) {
    s.set_nodelay(true).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
}
fn real_traffic(s: TcpStream) {
    let mut wire = BufReader::new(s);
    let mut line = String::new();
    wire.read_line(&mut line).unwrap();
    assert!(line.starts_with("INFO ") && line.ends_with("\r\n"));
    let info: Value = serde_json::from_str(&line[5..]).unwrap();
    assert!(info["version"].is_string());
    let writer = wire.get_mut();
    writer
        .write_all(b"CONNECT {\"verbose\":false}\r\nSUB private.subject sidA\r\n")
        .unwrap();
    write!(
        writer,
        "PUB private.subject private.reply {}\r\n",
        BODY.len()
    )
    .unwrap();
    writer.write_all(BODY).unwrap();
    writer
        .write_all(b"\r\nPUB private.subject 0\r\n\r\nPING\r\n")
        .unwrap();
    for (reply, body) in [(" private.reply", BODY), ("", b"".as_slice())] {
        line.clear();
        wire.read_line(&mut line).unwrap();
        assert_eq!(
            line,
            format!("MSG private.subject sidA{reply} {}\r\n", body.len())
        );
        let mut bytes = vec![0; body.len() + 2];
        wire.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes[..body.len()], body);
        assert_eq!(&bytes[body.len()..], b"\r\n");
    }
    line.clear();
    wire.read_line(&mut line).unwrap();
    assert_eq!(line, "PONG\r\n");
}

#[test]
#[ignore = "internal NATS client in the test-owned cgroup"]
fn client() {
    check_net();
    let cg = PathBuf::from(std::env::var_os("GEWY_NATS_SCOPE").unwrap());
    assert_eq!(cg.parent(), Some(Path::new("/sys/fs/cgroup")));
    assert!(
        cg.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("gewyvern-production-test-nats-")
    );
    fs::write(cg.join("cgroup.procs"), std::process::id().to_string()).unwrap();
    let port: u16 = std::env::var("GEWY_NATS_PORT").unwrap().parse().unwrap();
    let case = std::env::var("GEWY_NATS_CASE").unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    bounded(&s);
    if case == "broker" {
        real_traffic(s);
    } else {
        for chunk in stages(&case) {
            let mut got = vec![0; chunk.len()];
            s.read_exact(&mut got).unwrap();
            assert_eq!(&got, chunk);
            s.write_all(b"!").unwrap();
        }
    }
}

#[test]
#[ignore = "internal NATS coordinator in the offline peer namespace"]
fn isolated() {
    check_net();
    let dir = PathBuf::from(std::env::var_os("GEWY_NATS_OUT").unwrap());
    until(|| TcpStream::connect(("127.0.0.1", 4222)).is_ok());
    let cg = PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-nats-{}",
        std::process::id()
    ));
    fs::create_dir(&cg).unwrap();
    let scope = Scope(cg);
    for (case, outcome, lengths) in [
        ("broker", "framed", &[BODY.len(), 0][..]),
        ("split", "framed", &[5, 0][..]),
        ("partial-body", "partial_frame", &[][..]),
        ("partial-lf", "partial_frame", &[][..]),
        ("bad-tail", "malformed_frame", &[][..]),
        ("partial-after-valid", "partial_frame", &[][..]),
        ("bad-size", "malformed_frame", &[][..]),
        ("limit", "limit_reached", &[][..]),
        ("headers", "unsupported_type", &[][..]),
    ] {
        let dest = dir.join(case);
        fs::create_dir(&dest).unwrap();
        let listener = (case != "broker").then(|| TcpListener::bind(("127.0.0.1", 0)).unwrap());
        let port = listener
            .as_ref()
            .map_or(4222, |l| l.local_addr().unwrap().port());
        let mut capture = start_observer("capture-nats", &dest, &scope, port);
        if case == "broker" {
            let outside = TcpStream::connect(("127.0.0.1", port)).unwrap();
            bounded(&outside);
            real_traffic(outside);
        }
        let mut worker = Process(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "nats::client", "--ignored", "--nocapture"])
                .env("GEWY_NATS_SCOPE", &scope.0)
                .env("GEWY_NATS_PORT", port.to_string())
                .env("GEWY_NATS_CASE", case)
                .spawn()
                .unwrap(),
        );
        if let Some(l) = listener {
            l.set_nonblocking(true).unwrap();
            let mut conn = None;
            until(|| {
                conn = l.accept().ok();
                conn.is_some()
            });
            let mut s = conn.unwrap().0;
            bounded(&s);
            for chunk in stages(case) {
                s.write_all(chunk).unwrap();
                let mut ack = [0; 1];
                s.read_exact(&mut ack).unwrap();
                assert_eq!(&ack, b"!");
            }
        }
        assert!(wait(&mut worker, 10).success());
        signal(&capture, libc::SIGTERM);
        assert_eq!(
            wait(&mut capture, 10).code(),
            Some(if outcome == "framed" { 0 } else { 3 }),
            "{case}"
        );
        detached(&scope);
        let raw = fs::read_to_string(dest.join("report.json")).unwrap();
        let report: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(report["kind"], "nats_core_messages");
        assert_eq!(report["incomplete"], outcome != "framed");
        assert!(
            report["counters"]
                .as_object()
                .unwrap()
                .values()
                .all(|n| n == 0)
        );
        let rows = report["connections"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "outside-scope socket must not appear");
        assert_eq!(rows[0]["outcome"], outcome, "{case}");
        assert_eq!(
            rows[0]["events"],
            json!(
                lengths
                    .iter()
                    .map(|n| json!({"type":"message","payload_bytes":n}))
                    .collect::<Vec<_>>()
            )
        );
        for marker in [
            "private-error",
            "private.subject",
            "private.reply",
            "sidA",
            "private-payload",
            "server_id",
        ] {
            assert!(!raw.contains(marker));
        }
    }
}

#[test]
#[ignore = "Linux root/BPF and local NATS image; GEWY_NATS_OUT=fresh-directory"]
fn production_cli_nats() {
    let dir = PathBuf::from(std::env::var_os("GEWY_NATS_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    assert_eq!(
        private_peer::run(
            &dir,
            &["--memory=128m", "--pids-limit=64"],
            &[IMAGE, "--addr", "127.0.0.1", "--port", "4222"],
            &[],
            "GEWY_NATS_NET",
            "nats::isolated"
        ),
        0
    );
}
