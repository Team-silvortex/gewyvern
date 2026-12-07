use super::http_status::{start_observer, until};
use super::*;
use std::io::{BufRead, BufReader};
use std::net::Shutdown;

const IMAGE: &str =
    "axllent/mailpit@sha256:9b3a463be15354c0f0eba91697d80e3e0d8a5623ef0e627cacc836bc17fd5231";
const BODY: &str = "From: private-from@example.test\r\nTo: private-to@example.test\r\nSubject: private-subject\r\n\r\nDATA\r\n..\r\n250 private-body\r\n";
const ENVELOPE: [&str; 3] = [
    "EHLO private-client",
    "MAIL FROM:<private-from@example.test>",
    "RCPT TO:<private-to@example.test>",
];
fn out() -> PathBuf {
    PathBuf::from(std::env::var_os("GEWY_SMTP_OUT").unwrap())
}
fn check_net() {
    let ns = fs::read_link("/proc/self/ns/net").unwrap();
    assert_ne!(ns, fs::read_link("/proc/1/ns/net").unwrap());
    assert_eq!(
        Some(ns.as_os_str()),
        std::env::var_os("GEWY_SMTP_NET").as_deref()
    );
}
fn wire(s: TcpStream) -> BufReader<TcpStream> {
    s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    s.set_write_timeout(Some(Duration::from_secs(4))).unwrap();
    s.set_nodelay(true).unwrap();
    BufReader::new(s)
}
fn line(w: &mut BufReader<TcpStream>) -> String {
    let mut line = String::new();
    w.by_ref().take(2048).read_line(&mut line).unwrap();
    line.strip_suffix("\r\n").unwrap().to_owned()
}
fn send(w: &mut BufReader<TcpStream>, msg: &str) {
    write!(w.get_mut(), "{msg}\r\n").unwrap();
}
fn read_code(w: &mut BufReader<TcpStream>, code: u16) {
    for _ in 0..16 {
        let s = line(w);
        assert!(s.starts_with(&code.to_string()), "expected {code}, got {s}");
        if s.len() == 3 || s.as_bytes()[3] == b' ' {
            return;
        }
        assert_eq!(s.as_bytes()[3], b'-');
    }
    panic!("reply did not terminate");
}
fn final_code(case: &str) -> u16 {
    match case {
        "post-temp" => 451,
        "post-perm" => 550,
        _ => 250,
    }
}
fn client_io(case: &str, port: u16) {
    let mut w = wire(TcpStream::connect(("127.0.0.1", port)).unwrap());
    read_code(&mut w, 220);
    for cmd in ENVELOPE {
        send(&mut w, cmd);
        read_code(&mut w, 250);
    }
    send(&mut w, "DATA");
    if case == "pre-denied" {
        read_code(&mut w, 554);
    } else {
        read_code(&mut w, 354);
        w.get_mut().write_all(BODY.as_bytes()).unwrap();
        if case == "over-limit" {
            w.get_mut()
                .write_all(b"x\r\n".repeat(10).as_slice())
                .unwrap();
        }
        if case != "no-dot" {
            send(&mut w, ".");
        }
        if matches!(case, "no-dot" | "no-final") {
            w.get_mut().shutdown(Shutdown::Write).unwrap();
            assert!(w.fill_buf().unwrap().is_empty());
            return;
        }
        read_code(&mut w, final_code(case));
    }
    for (cmd, code) in [("NOOP", 250), ("RSET", 250), ("QUIT", 221)] {
        send(&mut w, cmd);
        read_code(&mut w, code);
    }
}
fn control(s: TcpStream, case: &str) {
    let mut w = wire(s);
    send(&mut w, "220 test");
    for cmd in ENVELOPE {
        assert_eq!(line(&mut w), cmd);
        if cmd.starts_with("EHLO") {
            send(&mut w, "250-private-greeting");
        }
        send(&mut w, "250 OK");
    }
    assert_eq!(line(&mut w), "DATA");
    if case == "pre-denied" {
        send(&mut w, "554 private-error");
    } else {
        if case == "early" {
            w.get_mut()
                .write_all(b"354 proceed\r\n250 too early\r\n")
                .unwrap();
        } else {
            send(&mut w, "354 proceed");
        }
        for expected in BODY.split_terminator("\r\n") {
            assert_eq!(line(&mut w), expected);
        }
        if case == "over-limit" {
            for _ in 0..10 {
                assert_eq!(line(&mut w), "x");
            }
        }
        if case != "no-dot" {
            assert_eq!(line(&mut w), ".");
        }
        if matches!(case, "no-dot" | "no-final") {
            assert!(w.fill_buf().unwrap().is_empty());
            return;
        }
        if case != "early" {
            send(&mut w, &format!("{} private-final", final_code(case)));
        }
    }
    for (cmd, response) in [
        ("NOOP", "250 text"),
        ("RSET", "250 text"),
        ("QUIT", "221 bye"),
    ] {
        assert_eq!(line(&mut w), cmd);
        send(&mut w, response);
    }
}

#[test]
#[ignore = "internal SMTP client scoped before connect"]
fn client() {
    check_net();
    let cg = PathBuf::from(std::env::var_os("GEWY_SMTP_SCOPE").unwrap());
    assert_eq!(cg.parent(), Some(Path::new("/sys/fs/cgroup")));
    assert!(
        cg.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("gewyvern-production-test-smtp-")
    );
    fs::write(cg.join("cgroup.procs"), std::process::id().to_string()).unwrap();
    client_io(
        &std::env::var("GEWY_SMTP_CASE").unwrap(),
        std::env::var("GEWY_SMTP_PORT").unwrap().parse().unwrap(),
    );
}

#[test]
#[ignore = "internal isolated Mailpit coordinator"]
fn isolated() {
    check_net();
    until(|| TcpStream::connect(("127.0.0.1", 1025)).is_ok());
    let cg = PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-smtp-{}",
        std::process::id()
    ));
    fs::create_dir(&cg).unwrap();
    let scope = Scope(cg);
    for case in [
        "accepted",
        "pre-denied",
        "post-temp",
        "post-perm",
        "no-dot",
        "no-final",
        "early",
        "over-limit",
    ] {
        let dir = out().join(case);
        fs::create_dir(&dir).unwrap();
        let listener = (case != "accepted").then(|| TcpListener::bind(("127.0.0.1", 0)).unwrap());
        let port = listener
            .as_ref()
            .map_or(1025, |l| l.local_addr().unwrap().port());
        let mut cap = start_observer("capture-smtp", &dir, &scope, port);
        if case == "accepted" {
            client_io(case, port);
        }
        let mut worker = Process(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "smtp::client", "--ignored", "--nocapture"])
                .env("GEWY_SMTP_SCOPE", &scope.0)
                .env("GEWY_SMTP_CASE", case)
                .env("GEWY_SMTP_PORT", port.to_string())
                .spawn()
                .unwrap(),
        );
        if let Some(l) = listener {
            l.set_nonblocking(true).unwrap();
            let mut sock = None;
            until(|| {
                sock = l.accept().ok();
                sock.is_some()
            });
            control(sock.unwrap().0, case);
        }
        assert!(wait(&mut worker, 10).success());
        signal(&cap, libc::SIGTERM);
        let rc = wait(&mut cap, 10).code();
        detached(&scope);
        let raw = fs::read_to_string(dir.join("report.json")).unwrap();
        let report: Value = serde_json::from_str(&raw).unwrap();
        let event = |phase, code, result| json!({"phase":phase,"smtp_code":code,"result":result});
        let mut events = vec![event("data_command", 354, "ready_for_body")];
        let outcome = match case {
            "accepted" | "post-temp" | "post-perm" => {
                events.push(event(
                    "end_of_data",
                    final_code(case),
                    match case {
                        "post-temp" => "temporary_failure",
                        "post-perm" => "permanent_failure",
                        _ => "accepted",
                    },
                ));
                "framed"
            }
            "pre-denied" => {
                events = vec![event("data_command", 554, "permanent_failure")];
                "framed"
            }
            "no-dot" => "awaiting_body_end",
            "no-final" => "awaiting_final_reply",
            "early" => {
                events.clear();
                "ambiguous_turn"
            }
            "over-limit" => {
                events.clear();
                "limit_reached"
            }
            _ => unreachable!(),
        };
        let rows = report["connections"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["outcome"], outcome, "{case}: {raw}");
        assert_eq!(rows[0]["events"], json!(events), "{case}");
        assert_eq!(report["incomplete"], outcome != "framed");
        assert_eq!(rc, Some(if outcome == "framed" { 0 } else { 3 }));
        assert_eq!(report["kind"], "smtp_data_turns");
        assert!(
            report["counters"]
                .as_object()
                .unwrap()
                .values()
                .all(|v| v == 0)
        );
        assert!(!raw.contains("private-") && !raw.contains("@example.test"));
    }
}

#[test]
#[ignore = "Linux root/BPF and pinned local Mailpit; GEWY_SMTP_OUT=fresh absolute directory"]
fn production_cli_smtp() {
    let dir = out();
    assert!(dir.is_absolute());
    fs::create_dir(&dir).unwrap();
    assert_eq!(
        private_peer::run(
            &dir,
            &[
                "--tmpfs",
                "/tmp:rw,nosuid,nodev,size=32m",
                "--memory=256m",
                "--pids-limit=64"
            ],
            &[
                IMAGE,
                "--smtp",
                "127.0.0.1:1025",
                "--listen",
                "127.0.0.1:8025",
                "--database",
                "/tmp/mailpit.db",
                "--smtp-disable-rdns",
                "--max",
                "8",
                "--disable-version-check"
            ],
            &[],
            "GEWY_SMTP_NET",
            "smtp::isolated"
        ),
        0
    );
}
