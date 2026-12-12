use super::boundaries::hash;
use super::http_status::until;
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
    run_peer(&out(), "workspace");
}

#[test]
#[ignore = "requires verified DEB/RPM payloads plus the isolated CoreDNS lab"]
fn packaged_cli_dns() {
    let root = out();
    assert!(root.is_absolute());
    fs::create_dir(&root).unwrap();
    let mut products = json!({});
    let mut reference = None;
    for origin in ["workspace", "deb", "rpm"] {
        let dir = root.join(origin);
        run_peer(&dir, origin);
        let report: Value =
            serde_json::from_slice(&fs::read(dir.join("summary.json")).unwrap()).unwrap();
        products[origin] = report["product"].clone();
        let cases = report["cases"].as_object().unwrap();
        if let Some(expected) = &reference {
            assert_eq!(cases, expected, "{origin} differs from the workspace CLI");
        } else {
            reference = Some(cases.clone());
        }
    }
    let summary = json!({
        "schema_version": 1, "arch": std::env::consts::ARCH,
        "kernel": fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "coredns": IMAGE, "dig": command_version(Path::new("/usr/bin/dig"), "-v"),
        "products": products, "common_cases": reference,
    });
    fs::write(
        root.join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}

fn run_peer(dir: &Path, origin: &str) {
    assert!(dir.is_absolute());
    fs::create_dir(dir).unwrap();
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
            dir,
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
            &[
                ("GEWY_DNS_FALLBACK_OUT", dir.to_str().unwrap()),
                ("GEWY_DNS_ORIGIN", origin)
            ],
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
    let (name, qtype) = match case.as_str() {
        "a" => ("ns.fallback.test.", "A"),
        "nodata" => ("ns.fallback.test.", "AAAA"),
        "nxdomain" => ("missing.fallback.test.", "A"),
        "fallback" | "tc-only" | "direct" => ("large.fallback.test.", "TXT"),
        _ => panic!("unknown case"),
    };
    let mut cmd = Command::new("/usr/bin/dig");
    cmd.args([
        "-r",
        "@127.0.0.1",
        name,
        qtype,
        "+noedns",
        "+nocookie",
        "+tries=1",
        "+time=2",
    ]);
    match case.as_str() {
        "a" | "nodata" | "nxdomain" | "fallback" => {}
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
    let status = if case == "nxdomain" {
        "NXDOMAIN"
    } else {
        "NOERROR"
    };
    assert!(stdout.contains(&format!("status: {status},")), "{stdout}");
    assert_eq!(
        stdout.contains("retrying in TCP mode"),
        case == "fallback",
        "{stdout}"
    );
    assert_eq!(stdout.contains(" tc "), case == "tc-only", "{stdout}");
    let answers = usize::from(matches!(case.as_str(), "a" | "fallback" | "direct"));
    assert!(stdout.contains(&format!("ANSWER: {answers},")), "{stdout}");
    if case == "a" {
        assert!(
            stdout.lines().any(|line| {
                let fields: Vec<_> = line.split_whitespace().collect();
                fields.first() == Some(&name) && fields.ends_with(&["IN", "A", "127.0.0.1"])
            }),
            "{stdout}"
        );
    }
    assert_eq!(
        stdout.matches(&format!("\"{}\"", "x".repeat(200))).count(),
        if matches!(case.as_str(), "fallback" | "direct") {
            3
        } else {
            0
        },
        "{stdout}"
    );
}

#[test]
#[ignore = "internal coordinator in offline DNS network namespace"]
fn isolated() {
    check_net();
    let origin = std::env::var("GEWY_DNS_ORIGIN").unwrap();
    let product = match origin.as_str() {
        "workspace" => CaptureProduct::workspace(),
        "deb" | "rpm" => {
            let root = PathBuf::from(std::env::var_os("GEWY_DNS_PACKAGES").unwrap());
            assert!(root.is_absolute());
            let pin = format!("GEWY_DNS_{}_SHA256", origin.to_uppercase());
            CaptureProduct::stage_package(
                &root.join(&origin),
                &std::env::var(&pin).expect(&pin),
                &out(),
                "dns",
                &["udp", "error"],
            )
        }
        _ => panic!("unexpected DNS product"),
    };
    let cli_version = product.checked_version();
    let entry_hashes = |entry: &str| {
        let registry = product.registry.join("dns").join(entry);
        json!({
            "main_sha256": hash(&fs::read(registry.join("main.gewy")).unwrap()),
            "manifest_sha256": hash(&fs::read(registry.join("gewy.pkg")).unwrap()),
        })
    };
    let provenance = json!({
        "cli_sha256": hash(&fs::read(&product.cli).unwrap()),
        "version": cli_version,
        "entries": {"udp":entry_hashes("udp"), "error":entry_hashes("error")},
    });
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
    let mut cases = json!({});
    for case in ["a", "nodata", "nxdomain", "fallback", "tc-only", "direct"] {
        cases[case] = dig_case(&product, &parent, &scope, "udp", case);
    }
    fs::create_dir(out().join("error")).unwrap();
    for case in ["a", "nodata", "nxdomain", "tc-only"] {
        cases["error"][case] = dig_case(&product, &parent, &scope, "error", case);
    }
    cases["reuse"] = reuse::run(&product, &scope);
    let summary = json!({"product":provenance, "cases":cases});
    fs::write(
        out().join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
    if origin != "workspace" {
        fs::remove_file(product.cli).unwrap();
    }
}

fn dig_case(
    product: &CaptureProduct,
    parent: &Scope,
    scope: &Scope,
    entry: &str,
    case: &str,
) -> Value {
    let base = if entry == "error" {
        out().join("error")
    } else {
        out()
    };
    let dir = base.join(case);
    fs::create_dir(&dir).unwrap();
    let udp_dir = dir.join("udp");
    let mut udp = product.start_entry(
        parent,
        53,
        &udp_dir,
        "dns",
        entry,
        &["--capture-seconds", "30"],
    );
    ready(&mut udp, &udp_dir);
    let mut tcp = (entry == "udp")
        .then(|| product.start_observer_for("capture-dns-tcp", &dir, scope, 53, &[], 30));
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
            .env("GEWY_DNS_FALLBACK_OUT", base)
            .spawn()
            .unwrap(),
    );
    assert!(wait(&mut client, 10).success());
    if let Some(p) = &tcp {
        signal(p, libc::SIGTERM);
    }
    signal(&udp, libc::SIGTERM);
    let tcp_exit = tcp.as_mut().map(|p| wait(p, 10).code().unwrap());
    let udp_exit = wait(&mut udp, 10).code();
    assert_eq!(udp_exit, Some(0), "{case}");
    assert!(tcp_exit.is_none_or(|code| code == 0), "{case}");
    detached(scope);
    detached(parent);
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
    let field = |name: &str| {
        dig.split_once(name)
            .expect(name)
            .1
            .split(',')
            .next()
            .unwrap()
    };
    let id = observed(";; ->>HEADER");
    let size = observed(";; MSG SIZE");
    let udp = check_udp(entry, case, &e, id, size);
    let tcp = tcp_exit.map(|_| check_tcp(case, &dir, id, size));
    json!({
        "dig": {
            "message_bytes":size,
            "status":field("status: "),
            "answers":field("ANSWER: ").parse::<u16>().unwrap(),
            "retried_tcp":dig.contains("retrying in TCP mode"),
        },
        "udp":udp, "udp_exit":udp_exit, "tcp":tcp, "tcp_exit":tcp_exit,
        "final_accounted":snap.final_accounted, "loss":snap.has_loss(), "detached":true,
    })
}

fn check_udp(entry: &str, case: &str, e: &ExportBundle, dig_id: u16, dig_size: u16) -> Value {
    let notices: Vec<_> = e
        .reasons
        .iter()
        .flat_map(|r| &r.l3.narrative)
        .filter(|line| line.text.contains("DNS truncated-response flag"))
        .map(|line| line.at)
        .collect();
    let stages: Vec<_> = e
        .program_flows
        .iter()
        .flat_map(|flow| &flow.stages)
        .filter_map(|stage| stage.phase.as_deref().map(|phase| (phase, stage.at)))
        .collect();
    if case == "direct" {
        assert!(e.facts.is_empty() && notices.is_empty() && stages.is_empty());
        assert!(e.protocol_ir.is_empty());
        return Value::Null;
    }
    assert_eq!(e.facts.len(), 2, "{case}");
    let [query, reply] = [PacketDir::Egress, PacketDir::Ingress].map(|dir| {
        e.facts
            .iter()
            .find_map(|f| match &f.kind {
                FactKind::PacketMeta(p) if p.dir == dir => {
                    assert_eq!(
                        (p.remote_port, p.l3_proto, p.l4_proto),
                        (Some(53), 0x800, 17)
                    );
                    Some((f.id, p))
                }
                _ => None,
            })
            .expect("missing DNS packet direction")
    });
    let q = &query.1.payload_bytes;
    let r = &reply.1.payload_bytes;
    let id = u16::from_be_bytes([r[&0], r[&1]]);
    assert_eq!(id, u16::from_be_bytes([q[&0], q[&1]]));
    assert_eq!(query.1.local_port, reply.1.local_port);
    assert_eq!(q[&2] & 0x82, 0);
    assert_eq!(r[&2] & 0x80, 0x80);
    let tc = r[&2] & 2 != 0;
    let rcode = r[&3] & 15;
    let answers = u16::from_be_bytes([r[&6], r[&7]]);
    assert_eq!(tc, matches!(case, "fallback" | "tc-only"));
    assert_eq!(rcode, if case == "nxdomain" { 3 } else { 0 });
    assert_eq!(answers, u16::from(case == "a"));
    let ir: Vec<_> = e.protocol_ir.iter().map(|r| r.operation.as_str()).collect();
    if entry == "error" {
        assert!(notices.is_empty());
        if case == "nxdomain" {
            assert_eq!(stages, [("receive_nxdomain", reply.0)]);
            assert_eq!(ir, ["dns_error"]);
        } else {
            assert!(
                stages.is_empty() && ir.is_empty(),
                "{case}: {stages:?}, {ir:?}"
            );
        }
    } else {
        assert_eq!(
            stages,
            [("send_request", query.0), ("receive_reply", reply.0)],
            "{case}"
        );
        assert_eq!(ir, ["dns_lookup"], "{case}");
        assert_eq!(notices, if tc { vec![reply.0] } else { vec![] });
    }
    // dig reports the final answer. A retry can have a different TCP ID and size.
    if case != "fallback" {
        assert_eq!(id, dig_id);
        assert_eq!(r.len(), usize::from(dig_size).min(128));
    }
    let phases: Vec<_> = stages.iter().map(|(phase, _)| phase).collect();
    json!({"phases":phases,"protocol_ir":ir,"tc_notices":notices.len(),"tc":tc,"header_rcode":rcode,
           "answers":answers,"response_prefix_bytes":r.len()})
}

fn check_tcp(case: &str, dir: &Path, id: u16, size: u16) -> Value {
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
    assert!(!raw.contains("fallback.test") && !raw.contains(&"x".repeat(50)));
    let rows = tcp["connections"].as_array().unwrap();
    if !matches!(case, "fallback" | "direct") {
        assert!(rows.is_empty());
        return Value::Null;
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
    json!({"query_bytes":q["message_bytes"],"response_bytes":r["message_bytes"],
        "question_type":r["question_type"],"header_rcode":r["header_rcode"]})
}
