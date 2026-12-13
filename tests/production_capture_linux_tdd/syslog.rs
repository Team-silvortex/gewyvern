//! Client-only, loopback UDP/514. Both receivers stay outside the observed cgroup.
use super::*;
use gewyvern::ledger::PacketDir;
use gewyvern::packet_capture::MAX_UDP_CAPTURE_PREFIX;
use std::os::unix::fs::DirBuilderExt;

const MARKER: &str = "gewy-syslog-fixture";
const SCOPE_PREFIX: &str = "gewyvern-production-test-syslog-";

#[test]
#[ignore = "internal worker for the Syslog loopback test"]
fn sender() {
    let scope = PathBuf::from(std::env::var_os("GEWY_SYSLOG_SCOPE").unwrap());
    assert_eq!(scope.parent(), Some(Path::new("/sys/fs/cgroup")));
    assert!(
        scope
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with(SCOPE_PREFIX)
    );
    fs::write(scope.join("cgroup.procs"), std::process::id().to_string()).unwrap();
    for (format, priority) in [
        ("--rfc5424=notq,nohost", "user.notice"),
        ("--rfc3164", "local0.err"),
    ] {
        let status = Command::new("/usr/bin/logger")
            .env_clear()
            .args([
                "--udp",
                "--server",
                "127.0.0.1",
                "--port",
                "514",
                "--tag",
                "fixture",
                "--priority",
                priority,
                format,
                MARKER,
            ])
            .status()
            .unwrap();
        assert!(status.success());
    }
    let client = UdpSocket::bind("[::1]:0").unwrap();
    client.connect("[::1]:514").unwrap();
    let short = format!("<13>1 - host app - id - {MARKER}");
    let boundary = format!("<13>1 - {} fixture - id -", "h".repeat(105));
    assert_eq!(boundary.len(), MAX_UDP_CAPTURE_PREFIX);
    for line in [
        short.clone(),
        short,
        format!("<191>1 - host app - id - {MARKER}{}", "x".repeat(180)),
        boundary.clone(),
        format!("{boundary}x"),
        "<192>1 - - - - - -".to_string(),
    ] {
        assert_eq!(client.send(line.as_bytes()).unwrap(), line.len());
    }
}

fn run(scope: &Scope, dir: &Path, receivers: &[UdpSocket; 2], summary: bool) -> Value {
    let mut args = vec!["--capture-seconds", "30"];
    if summary {
        args.push("--summary-only");
    }
    let mut capture = start_udp_entry(scope, 514, dir, "syslog", "udp", &args);
    ready(&mut capture, dir);
    let mut worker = Process(
        Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "syslog::sender", "--nocapture"])
            .env("GEWY_SYSLOG_SCOPE", &scope.0)
            .spawn()
            .unwrap(),
    );
    assert!(wait(&mut worker, 10).success());
    let mut packets = Vec::new();
    for (receiver, count) in receivers.iter().zip([2, 6]) {
        receiver
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        for _ in 0..count {
            let mut buf = [0; 1024];
            let (len, source) = receiver.recv_from(&mut buf).unwrap();
            assert!(source.ip().is_loopback());
            packets.push((source, buf[..len].to_vec()));
        }
    }
    assert!(packets[0].1.starts_with(b"<13>1 "));
    assert!(packets[1].1.starts_with(b"<131>"));
    assert_eq!(packets[2], packets[3]);
    signal(&capture, libc::SIGTERM);
    assert!(wait(&mut capture, 10).success());
    detached(scope);
    let snap = snapshot(dir);
    assert_eq!(snap.state, CaptureState::Stopped);
    assert!(snap.final_accounted && snap.reconciles() && !snap.incomplete && !snap.has_loss());
    assert_eq!(snap.retained, packets.len() as u64);
    let mut report = json!({
        "matched": snap.kernel.matched, "received": snap.received,
        "retained": snap.retained, "receiver_datagrams": packets.len(),
        "loss": snap.has_loss(), "reconciles": snap.reconciles(),
        "final_accounted": snap.final_accounted, "detached": true
    });
    if summary {
        let raw = fs::read_to_string(dir.join("export.json")).unwrap();
        let data: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(data["accepted_facts"], 8);
        assert_eq!(
            data["syslog_udp_counts"],
            json!({
                "outbound_datagrams": 8, "rfc5424_headers": 5, "bsd_headers": 1,
                "unclassified": 2, "partial_samples": 2, "severity_counts": [0,0,0,1,0,4,0,1]
            })
        );
        assert!(
            data.get("facts").is_none() && !raw.contains(MARKER) && !raw.contains("payload_bytes")
        );
        report["syslog_udp_counts"] = data["syslog_udp_counts"].clone();
        report["primary_failure_mode"] = data["primary_failure_mode"].clone();
        report["fixture_marker_present"] = json!(raw.contains(MARKER));
        return report;
    }
    let export = export(dir);
    assert_eq!(export.facts.len(), packets.len());
    let mut phases: Vec<_> = export
        .program_flows
        .iter()
        .flat_map(|flow| &flow.stages)
        .filter(|s| s.phase.as_deref() == Some("send_syslog_message"))
        .map(|s| s.at)
        .collect();
    phases.sort_unstable();
    assert_eq!(
        phases,
        export.facts[..6].iter().map(|f| f.id).collect::<Vec<_>>()
    );
    assert_eq!(export.protocol_ir.len(), 1);
    assert_eq!(export.protocol_ir[0].operation, "syslog_udp_message");
    let mut last_cookie = None;
    for (fact, (source, bytes)) in export.facts.iter().zip(packets) {
        let FactKind::PacketMeta(p) = &fact.kind else {
            panic!("expected UDP metadata")
        };
        assert_eq!(
            (p.dir, p.remote_port, p.local_port),
            (PacketDir::Egress, Some(514), Some(source.port()))
        );
        assert_eq!(
            p.tot_len as usize,
            bytes.len() + if source.is_ipv4() { 28 } else { 48 }
        );
        assert_eq!(p.l3_proto, if source.is_ipv4() { 0x0800 } else { 0x86dd });
        if source.is_ipv6() {
            let cookie = p.sk_cookie.filter(|&c| c != 0).unwrap();
            assert_eq!(*last_cookie.get_or_insert(cookie), cookie);
        }
        let prefix = &bytes[..bytes.len().min(MAX_UDP_CAPTURE_PREFIX)];
        assert_eq!(p.payload_bytes.len(), prefix.len());
        assert!(
            prefix
                .iter()
                .enumerate()
                .all(|(i, b)| p.payload_bytes.get(&(i as u16)) == Some(b))
        );
    }
    report["prefixes_matched"] = json!(export.facts.len());
    report["message_stages"] = json!(phases.len());
    report["operation"] = json!(export.protocol_ir[0].operation);
    report
}

#[test]
#[ignore = "isolated Linux guest, UDP/514, util-linux logger, cgroup v2, BPF and bpftool"]
fn udp_logger() {
    let out = PathBuf::from(std::env::var_os("GEWY_SYSLOG_OUT").unwrap());
    assert!(out.is_absolute());
    fs::DirBuilder::new().mode(0o700).create(&out).unwrap();
    let receivers = [
        UdpSocket::bind("127.0.0.1:514").unwrap(),
        UdpSocket::bind("[::1]:514").unwrap(),
    ];
    let path = PathBuf::from(format!(
        "/sys/fs/cgroup/{SCOPE_PREFIX}{}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    let scope = Scope(path);
    let full = run(&scope, &out.join("full"), &receivers, false);
    let summary = run(&scope, &out.join("summary"), &receivers, true);
    let product = CaptureProduct::workspace();
    let proof = json!({
        "schema_version": 1, "test": "syslog::udp_logger",
        "cli_version": product.checked_version(),
        "cli_sha256": boundaries::hash(&fs::read(&product.cli).unwrap()),
        "package_main_sha256": boundaries::hash(&fs::read(product.registry.join("syslog/udp/main.gewy")).unwrap()),
        "logger": command_version(Path::new("/usr/bin/logger"), "--version"),
        "full": full, "summary": summary
    });
    fs::write(
        out.join("proof.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
    println!("syslog_udp_proof={proof}");
}
