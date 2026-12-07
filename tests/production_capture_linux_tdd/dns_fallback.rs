use super::http_status::{start_observer, until};
use super::*;
use gewyvern::ledger::PacketDir;

#[path = "dns_reuse.rs"]
mod reuse;

const IMAGE: &str =
    "coredns/coredns@sha256:0a9d8c8ddf34347eb59aad9a8784f0710de88d6d112726d11d271f9bc6daca26";
fn out() -> PathBuf {
    PathBuf::from(std::env::var_os("GEWY_DNS_FALLBACK_OUT").unwrap())
}
fn check_net() {
    let ns = fs::read_link("/proc/self/ns/net").unwrap();
    assert_eq!(
        Some(ns.as_os_str()),
        std::env::var_os("GEWY_DNS_NET").as_deref()
    );
    assert_ne!(ns, fs::read_link("/proc/1/ns/net").unwrap());
}
#[test]
#[ignore = "Linux root/BPF, dig and pinned CoreDNS; GEWY_DNS_FALLBACK_OUT=fresh directory"]
fn production_cli_dns_fallback() {
    let dir = out();
    assert!(dir.is_absolute());
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("Corefile"),
        ".:53 {\n bind 127.0.0.1\n file /zone fallback.test\n}\n",
    )
    .unwrap();
    let txt = "x".repeat(200);
    fs::write(dir.join("zone"),format!("$ORIGIN fallback.test.\n$TTL 60\n@ IN SOA ns hostmaster 1 60 60 60 60\n@ IN NS ns\nns IN A 127.0.0.1\nlarge IN TXT \"{txt}\" \"{txt}\" \"{txt}\"\n")).unwrap();
    let config = format!("{}:/Corefile:ro", dir.join("Corefile").display());
    let zone = format!("{}:/zone:ro", dir.join("zone").display());
    assert_eq!(
        private_peer::run(
            &dir,
            &[
                "--memory=128m",
                "--pids-limit=64",
                "--cap-add=NET_BIND_SERVICE",
                "-v",
                &config,
                "-v",
                &zone
            ],
            &[IMAGE, "-conf", "/Corefile"],
            &[],
            "GEWY_DNS_NET",
            "dns_fallback::isolated"
        ),
        0
    );
}

fn enter_client_scope() {
    check_net();
    let scope = PathBuf::from(std::env::var_os("GEWY_DNS_SCOPE").unwrap());
    assert_eq!(scope.file_name().unwrap(), "client");
    let parent = scope.parent().unwrap();
    assert_eq!(parent.parent(), Some(Path::new("/sys/fs/cgroup")));
    assert!(
        parent
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("gewyvern-production-test-dns-")
    );
    fs::write(scope.join("cgroup.procs"), std::process::id().to_string()).unwrap();
}

#[test]
#[ignore = "internal dig client, enters owned cgroup before opening sockets"]
fn client() {
    enter_client_scope();
    let case = std::env::var("GEWY_DNS_CASE").unwrap();
    let mut cmd = Command::new("/usr/bin/dig");
    cmd.args([
        "-r",
        "@127.0.0.1",
        "large.fallback.test.",
        "TXT",
        "+noedns",
        "+nocookie",
        "+tries=1",
        "+time=2",
    ]);
    match case.as_str() {
        "fallback" => {}
        "tc-only" => {
            cmd.arg("+ignore");
        }
        "direct" => {
            cmd.arg("+tcp");
        }
        _ => panic!("unknown case"),
    }
    let result = cmd.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8(result.stdout).unwrap();
    fs::write(out().join(&case).join("dig.txt"), &stdout).unwrap();
    assert!(stdout.contains("status: NOERROR"), "{stdout}");
    assert_eq!(
        stdout.contains("retrying in TCP mode"),
        case == "fallback",
        "{stdout}"
    );
    assert_eq!(stdout.contains(" tc "), case == "tc-only", "{stdout}");
    assert_eq!(
        stdout.matches(&format!("\"{}\"", "x".repeat(200))).count(),
        if case == "tc-only" { 0 } else { 3 },
        "{stdout}"
    );
}

#[test]
#[ignore = "internal coordinator in offline DNS network namespace"]
fn isolated() {
    check_net();
    until(|| TcpStream::connect(("127.0.0.1", 53)).is_ok());
    let cg = PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-dns-{}",
        std::process::id()
    ));
    fs::create_dir(&cg).unwrap();
    let parent = Scope(cg);
    let child = parent.0.join("client");
    fs::create_dir(&child).unwrap();
    let scope = Scope(child);
    for case in ["fallback", "tc-only", "direct"] {
        let dir = out().join(case);
        fs::create_dir(&dir).unwrap();
        let udp_dir = dir.join("udp");
        let mut udp = start_udp_port(&parent, 53, &udp_dir, &["--capture-seconds", "30"]);
        ready(&mut udp, &udp_dir);
        let mut tcp = start_observer("capture-dns-tcp", &dir, &scope, 53);
        let mut client = Process(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "dns_fallback::client",
                    "--ignored",
                    "--nocapture",
                ])
                .env("GEWY_DNS_SCOPE", &scope.0)
                .env("GEWY_DNS_CASE", case)
                .spawn()
                .unwrap(),
        );
        assert!(wait(&mut client, 10).success());
        for p in [&mut tcp, &mut udp] {
            signal(p, libc::SIGTERM);
            assert!(wait(p, 10).success(), "{case}");
        }
        detached(&scope);
        detached(&parent);
        let snap = snapshot(&udp_dir);
        assert!(snap.final_accounted && !snap.incomplete && !snap.has_loss());
        let e = export(&udp_dir);
        let dig = fs::read_to_string(dir.join("dig.txt")).unwrap();
        let observed = |prefix: &str| -> u16 {
            let line = dig
                .lines()
                .find(|line| line.starts_with(prefix))
                .expect(prefix);
            line.split_whitespace().last().unwrap().parse().unwrap()
        };
        let id = observed(";; ->>HEADER");
        let size = observed(";; MSG SIZE");
        let mut seen = Vec::new();
        for f in &e.facts {
            let FactKind::PacketMeta(p) = &f.kind else {
                panic!("not a packet")
            };
            assert_eq!(p.remote_port, Some(53));
            if case == "tc-only" && p.dir == PacketDir::Ingress {
                assert_eq!(
                    u16::from_be_bytes([p.payload_bytes[&0], p.payload_bytes[&1]]),
                    id
                );
                assert_eq!(p.payload_bytes.len(), usize::from(size));
            }
            seen.push((p.dir, p.payload_bytes[&2] & 0x82));
        }
        let notices: Vec<_> = e
            .reasons
            .iter()
            .flat_map(|r| &r.l3.narrative)
            .filter(|line| line.text.contains("DNS truncated-response flag"))
            .map(|line| line.at)
            .collect();
        if case == "direct" {
            assert!(seen.is_empty());
            assert!(notices.is_empty());
        } else {
            assert_eq!(seen.len(), 2);
            assert!(
                seen.contains(&(PacketDir::Egress, 0))
                    && seen.contains(&(PacketDir::Ingress, 0x82)),
                "{seen:?}"
            );
            assert_eq!(
                notices,
                e.facts
                    .iter()
                    .filter(
                        |f| matches!(&f.kind, FactKind::PacketMeta(p) if p.dir==PacketDir::Ingress)
                    )
                    .map(|f| f.id)
                    .collect::<Vec<_>>()
            );
        }
        let raw = fs::read_to_string(dir.join("report.json")).unwrap();
        let tcp: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(tcp["incomplete"], false);
        assert_eq!(tcp["kind"], "dns_tcp_frames");
        assert!(
            tcp["counters"]
                .as_object()
                .unwrap()
                .values()
                .all(|v| v == 0)
        );
        assert!(!raw.contains("large.fallback.test") && !raw.contains(&"x".repeat(50)));
        let rows = tcp["connections"].as_array().unwrap();
        if case == "tc-only" {
            assert!(rows.is_empty());
            continue;
        }
        assert_eq!(rows.len(), 1);
        let frames = |key: &str| {
            let side = &rows[0][key];
            assert_eq!(side["outcome"], "framed");
            let list = side["frames"].as_array().unwrap();
            assert_eq!(list.len(), 1);
            &list[0]
        };
        let q = frames("queries");
        let r = frames("responses");
        assert_eq!(q["message_id"], r["message_id"]);
        assert_eq!(r["message_id"], id);
        assert_eq!(q["message_bytes"], 37);
        assert!(size > 512);
        assert_eq!(r["message_bytes"], size);
        for frame in [q, r] {
            assert_eq!(frame.as_object().unwrap().len(), 6);
            assert_eq!(frame["question_type"], 16);
            assert_eq!(frame["question_class"], 1);
            assert_eq!(frame["tc"], false);
            assert_eq!(frame["header_rcode"], 0);
        }
    }
    reuse::run(&scope);
}
