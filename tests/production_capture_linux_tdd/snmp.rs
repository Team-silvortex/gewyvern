//! Read-only SNMP on a private loopback. No external addresses or credentials.
use super::boundaries::hash;
use super::*;
use gewyvern::ledger::PacketDir;
use gewyvern::validation_harness::ValidationError;
use std::os::unix::fs::PermissionsExt;

#[path = "../../src/validation_harness/linux_tcp_capture/linux/udp_snmp/wire.rs"]
mod wire;

const IMAGE: &str = "sha256:47bcb964731d1bfe709363eb9254963d8dac409f148d28e793b674b268541e30";
const CONFIG: &str = include_str!("../../ebpf/validation/snmp/snmpd.conf");
const ENTRIES: [&str; 3] = ["get", "get-next", "bulk"];
const AGENT: &str = "127.0.0.1:161";
const RELAY: &str = "127.0.0.2:161";

fn check_net() {
    let net = fs::read_link("/proc/self/ns/net").unwrap();
    assert_ne!(net, fs::read_link("/proc/1/ns/net").unwrap());
    assert_eq!(net.as_os_str(), std::env::var_os("GEWY_SNMP_NET").unwrap());
}

fn out() -> PathBuf {
    PathBuf::from(std::env::var_os("GEWY_SNMP_OUT").unwrap())
}

fn socket(remote: &str) -> UdpSocket {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.connect(remote).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    s
}

fn query(case: &str, id: u32) -> Vec<u8> {
    let (pdu, oid) = match case {
        "get" | "timeout-only" | "timeout-recovery" => (0xa0, wire::LOCATION),
        "get-next" => (0xa1, wire::PREVIOUS),
        "bulk" => (0xa5, wire::PREVIOUS),
        "no-such-object" | "no-such-name" => (0xa0, wire::UNKNOWN),
        _ => panic!("unexpected SNMP case"),
    };
    let mut bytes = wire::query(pdu, id, wire::COMMUNITY, oid);
    if case == "no-such-name" {
        // This fixture uses the short-form sequence followed by INTEGER version.
        bytes[4] = 0;
    }
    bytes
}

// The client talks to a test relay only for this control. Check both real
// replies before dropping the first and forwarding the second unchanged.
fn relay(recovery: bool) -> thread::JoinHandle<()> {
    let front = UdpSocket::bind(RELAY).unwrap();
    front
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let upstream = socket(AGENT);
    thread::spawn(move || {
        let mut first = None;
        for id in 1..=if recovery { 2 } else { 1 } {
            let mut buf = [0; 129];
            let (n, addr) = front.recv_from(&mut buf).unwrap();
            assert_eq!(*first.get_or_insert(addr), addr);
            assert!(buf[..n] == query("timeout-recovery", id));
            assert_eq!(upstream.send(&buf[..n]).unwrap(), n);
            let n = upstream.recv(&mut buf).unwrap();
            wire::check_reply(&buf[..n], id, false).unwrap();
            if id == 2 {
                assert_eq!(front.send_to(&buf[..n], addr).unwrap(), n);
            }
        }
    })
}

#[test]
#[ignore = "internal independent SNMP client in the isolated namespace"]
fn client() {
    check_net();
    let scope = PathBuf::from(std::env::var_os("GEWY_SNMP_SCOPE").unwrap());
    assert_eq!(scope.parent(), Some(Path::new("/sys/fs/cgroup")));
    assert!(
        scope
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("gewyvern-production-test-snmp-")
    );
    fs::write(scope.join("cgroup.procs"), std::process::id().to_string()).unwrap();
    let case = std::env::var("GEWY_SNMP_CASE").unwrap();
    let recovery = case == "timeout-recovery";
    let drop_first = recovery || case == "timeout-only";
    let s = socket(if drop_first { RELAY } else { AGENT });
    let mut packets = Vec::new();
    for id in 1..=if recovery { 2 } else { 1 } {
        let q = query(&case, id);
        let timeout = drop_first && id == 1;
        s.set_read_timeout(Some(Duration::from_millis(if timeout {
            350
        } else {
            2000
        })))
        .unwrap();
        let started = Instant::now();
        assert_eq!(s.send(&q).unwrap(), q.len());
        packets.push(hash(&q));
        let mut buf = [0; 129];
        if timeout {
            let error = s.recv(&mut buf).unwrap_err();
            assert!(matches!(
                error.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            ));
            assert!(started.elapsed() >= Duration::from_millis(300));
            continue;
        }
        let n = s.recv(&mut buf).unwrap();
        if case == "no-such-name" {
            wire::check_response(&buf[..n], id, wire::Reply::NoSuchName).unwrap();
        } else {
            wire::check_reply(&buf[..n], id, case == "no-such-object").unwrap();
        }
        packets.push(hash(&buf[..n]));
    }
    let oracle = json!({
        "cookie":socket2::SockRef::from(&s).cookie().unwrap(),
        "port":s.local_addr().unwrap().port(), "packets":packets
    });
    fs::write(
        out().join(&case).join("oracle.json"),
        serde_json::to_vec(&oracle).unwrap(),
    )
    .unwrap();
}

fn exposes_fixture(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("\"payload_bytes\"") {
        return true;
    }
    let compact = lower.replace([' ', '\n', '\t', '\r'], "");
    [wire::COMMUNITY, wire::LOCATION_VALUE]
        .iter()
        .any(|marker| {
            let hex = marker
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>();
            let decimal = marker.iter().map(u8::to_string).collect::<Vec<_>>();
            lower.contains(std::str::from_utf8(marker).unwrap())
                || compact.contains(&hex.concat())
                || compact.contains(&hex.join(","))
                || compact.contains(&decimal.join(","))
        })
}

#[test]
fn marker_check_catches_log_and_json_representations() {
    for marker in [wire::COMMUNITY, wire::LOCATION_VALUE] {
        assert!(exposes_fixture(std::str::from_utf8(marker).unwrap()));
        assert!(exposes_fixture(&format!("{marker:02x?}")));
        assert!(exposes_fixture(&json!({"bytes":marker}).to_string()));
    }
    assert!(exposes_fixture(
        r#"{"payload_bytes":[{"offset":0,"value":1}]}"#
    ));
    assert!(!exposes_fixture(r#"{"phase":"receive_get_response"}"#));
}

fn check_outputs(dir: &Path, summary: bool) -> Value {
    for name in ["export.json", "status.json"] {
        let permissions = fs::metadata(dir.join(name)).unwrap().permissions();
        assert_eq!(permissions.mode() & 0o777, 0o600, "{name} must be private");
    }
    for name in ["status.json", "stderr.log", "stdout.log"] {
        assert!(
            !exposes_fixture(&fs::read_to_string(dir.join(name)).unwrap()),
            "unexpected SNMP bytes in {name}"
        );
    }
    let mut data: Value =
        serde_json::from_slice(&fs::read(dir.join("export.json")).unwrap()).unwrap();
    // Packet facts are the replay input. Exempt only their raw packet fields,
    // not the narratives, IR, debug metadata or the rest of the export.
    if summary {
        assert_eq!(data["kind"], "single");
        assert!(data.get("facts").is_none());
        assert_eq!(data["rejected_facts"], 0);
    } else {
        for fact in data["facts"].as_array_mut().unwrap() {
            let kind = fact["kind"].as_object_mut().unwrap();
            assert!(kind.remove("payload_bytes").is_some());
        }
    }
    assert!(
        !exposes_fixture(&data.to_string()),
        "SNMP marker outside packet facts"
    );
    data
}

fn run_case(product: &CaptureProduct, scope: &Scope, case: &str, summary: bool) -> Value {
    let base = if summary {
        out().join("summaries")
    } else {
        out()
    };
    let dir = base.join(case);
    fs::create_dir(&dir).unwrap();
    let entry = match case {
        "get-next" | "bulk" => case,
        _ => "get",
    };
    let cap = dir.join("capture");
    let mut capture = product.start_entry(
        scope,
        161,
        &cap,
        "snmp",
        entry,
        if summary {
            &["--capture-seconds", "20", "--summary-only"]
        } else {
            &["--capture-seconds", "20"]
        },
    );
    ready(&mut capture, &cap);
    let recovery = case == "timeout-recovery";
    let timeout_only = case == "timeout-only";
    let relay = (recovery || timeout_only).then(|| relay(recovery));
    let mut peer = Process(
        Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "snmp::client", "--nocapture"])
            .env("GEWY_SNMP_CASE", case)
            .env("GEWY_SNMP_SCOPE", &scope.0)
            .env("GEWY_SNMP_OUT", base)
            .spawn()
            .unwrap(),
    );
    assert!(wait(&mut peer, 10).success(), "{case}");
    if let Some(thread) = relay {
        thread.join().unwrap();
    }
    signal(&capture, libc::SIGTERM);
    let exit = wait(&mut capture, 10);
    assert!(exit.success());
    detached(scope);
    let data = check_outputs(&cap, summary);
    let snap = snapshot(&cap);
    assert!(snap.final_accounted && !snap.incomplete && !snap.has_loss());
    let client: Value =
        serde_json::from_slice(&fs::read(dir.join("oracle.json")).unwrap()).unwrap();
    let requests = if recovery { 2 } else { 1 };
    let replies = usize::from(!timeout_only);
    let count = requests + replies;
    assert_eq!(snap.retained, count as u64);
    assert_eq!(client["packets"].as_array().unwrap().len(), count);
    if summary {
        assert_eq!(data["accepted_facts"], count);
        assert_eq!(
            data["primary_failure_mode"],
            if timeout_only { "no_response" } else { "none" }
        );
        assert_eq!(
            data["primary_failure_detail"],
            if timeout_only {
                "request_sent_no_reply"
            } else {
                "none"
            }
        );
        return json!({"exit":exit.code(), "accepted_facts":data["accepted_facts"],
            "snmp_response_counts":data["snmp_response_counts"],
            "primary_failure_mode":data["primary_failure_mode"],
            "primary_failure_detail":data["primary_failure_detail"],"markers_found":false});
    }
    let observed = export(&cap);
    assert_eq!(observed.facts.len(), count);
    for (i, fact) in observed.facts.iter().enumerate() {
        let FactKind::PacketMeta(p) = &fact.kind else {
            panic!("not a packet")
        };
        let reply = i == requests;
        assert_eq!(
            p.dir,
            if reply {
                PacketDir::Ingress
            } else {
                PacketDir::Egress
            }
        );
        assert_eq!(
            (p.l3_proto, p.l4_proto, p.remote_port),
            (0x0800, 17, Some(161))
        );
        assert!(p.sk_cookie.is_some() && p.sk_cookie == client["cookie"].as_u64());
        assert_eq!(p.local_port.map(u64::from), client["port"].as_u64());
        let bytes: Vec<_> = (0..p.payload_bytes.len())
            .map(|at| p.payload_bytes[&(at as u16)])
            .collect();
        assert_eq!(p.tot_len as usize, bytes.len() + 28);
        assert!(
            hash(&bytes) == client["packets"][i],
            "kernel and client bytes differ"
        );
        assert!(
            bytes
                .windows(wire::COMMUNITY.len())
                .any(|v| v == wire::COMMUNITY)
        );
        let value_present = bytes
            .windows(wire::LOCATION_VALUE.len())
            .any(|v| v == wire::LOCATION_VALUE);
        assert_eq!(value_present, reply && !case.starts_with("no-such-"));
    }
    let phases: Vec<_> = observed
        .program_flows
        .iter()
        .flat_map(|flow| &flow.stages)
        .filter_map(|s| s.phase.as_deref().map(|phase| (phase, s.at)))
        .collect();
    let operation = entry.replace('-', "_");
    let ir: Vec<_> = observed
        .protocol_ir
        .iter()
        .map(|ir| &ir.operation)
        .collect();
    assert_eq!(ir, [&format!("snmp_{operation}")]);
    let request = format!("send_{operation}_request");
    let response = format!("receive_{operation}_response");
    assert!(phases.contains(&(request.as_str(), observed.facts[0].id)));
    assert_eq!(
        phases
            .iter()
            .filter(|(phase, _)| *phase == response)
            .count(),
        replies
    );
    for &(phase, at) in &phases {
        assert!(if phase == request {
            observed.facts[..requests].iter().any(|f| f.id == at)
        } else {
            phase == response && at == observed.facts[count - 1].id
        });
    }
    json!({"entry":entry, "exit":exit.code(), "requests":requests, "replies":replies,
        "phases":phases.iter().map(|p| p.0).collect::<Vec<_>>(),
        "protocol_ir":ir,
        "final_accounted":snap.final_accounted, "loss":snap.has_loss(), "detached":true})
}

#[test]
#[ignore = "internal coordinator in offline Net-SNMP namespace"]
fn isolated() {
    check_net();
    let origin = std::env::var("GEWY_SNMP_ORIGIN").unwrap();
    let product = match origin.as_str() {
        "workspace" => CaptureProduct::workspace(),
        "deb" | "rpm" => {
            let root = PathBuf::from(std::env::var_os("GEWY_SNMP_PACKAGES").unwrap());
            assert!(root.is_absolute());
            let pin = format!("GEWY_SNMP_{}_SHA256", origin.to_uppercase());
            CaptureProduct::stage_package(
                &root.join(&origin),
                &std::env::var(&pin).expect(&pin),
                &out(),
                "snmp",
                &ENTRIES,
            )
        }
        _ => panic!("unexpected SNMP product"),
    };
    let version = product.checked_version();
    let mut entries = json!({});
    for entry in ENTRIES {
        let dir = product.registry.join("snmp").join(entry);
        entries[entry] = json!({
            "main_sha256":hash(&fs::read(dir.join("main.gewy")).unwrap()),
            "manifest_sha256":hash(&fs::read(dir.join("gewy.pkg")).unwrap()),
        });
    }
    let probe = socket(AGENT);
    probe
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    http_status::until(|| {
        let mut buf = [0; 129];
        probe.send(&query("get", 1)).is_ok()
            && probe
                .recv(&mut buf)
                .is_ok_and(|n| wire::check_reply(&buf[..n], 1, false).is_ok())
    });
    let cg = PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-snmp-{}",
        std::process::id()
    ));
    fs::create_dir(&cg).unwrap();
    let scope = Scope(cg);
    let mut cases = json!({});
    let legacy = origin != "workspace"
        && std::env::var("GEWY_SNMP_PACKAGE_COUNTS").as_deref() == Ok("absent");
    let mut counts = Value::Null;
    fs::create_dir(out().join("summaries")).unwrap();
    for case in [
        "get",
        "get-next",
        "bulk",
        "no-such-object",
        "no-such-name",
        "timeout-only",
        "timeout-recovery",
    ] {
        cases[case] = run_case(&product, &scope, case, false);
        cases[case]["summary_only"] = run_case(&product, &scope, case, true);
        let observed = cases[case]["summary_only"]
            .as_object_mut()
            .unwrap()
            .remove("snmp_response_counts")
            .unwrap();
        if legacy {
            assert!(observed.is_null(), "expected a pre-counter package");
        } else {
            assert_eq!(
                observed,
                json!({
                    "response_pdus":usize::from(case != "timeout-only"),
                    "error_status_pdus":usize::from(case == "no-such-name"),
                    "no_such_name_pdus":usize::from(case == "no-such-name"),
                    "no_such_object_bindings":usize::from(case == "no-such-object"),
                    "no_such_instance_bindings":0, "end_of_mib_view_bindings":0,
                }),
                "{origin} {case}"
            );
            counts[case] = observed;
        }
    }
    let summary = json!({"product":{"version":version,"cli_sha256":hash(&fs::read(&product.cli).unwrap()),"entries":entries,
        "snmp_response_counts":counts},"cases":cases});
    assert!(!exposes_fixture(&summary.to_string()));
    fs::write(
        out().join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
    if origin != "workspace" {
        fs::remove_file(product.cli).unwrap();
    }
}

#[test]
#[ignore = "Linux root, cgroup BPF, pinned Net-SNMP image and verified DEB/RPM"]
fn packaged_cli_snmp() {
    let root = out();
    assert!(root.is_absolute());
    fs::create_dir(&root).unwrap();
    let config = CONFIG.replace("agentaddress udp:161", "agentaddress udp:127.0.0.1:161");
    let path = root.join("snmpd.conf");
    fs::write(&path, &config).unwrap();
    let mount = format!("{}:/snmpd.conf:ro", path.display());
    let mut products = json!({});
    let mut cases = Value::Null;
    for origin in ["workspace", "deb", "rpm"] {
        let dir = root.join(origin);
        fs::create_dir(&dir).unwrap();
        let exit = private_peer::run(
            &dir,
            &[
                "--memory=128m",
                "--pids-limit=64",
                "--cap-add=NET_BIND_SERVICE",
                "--tmpfs",
                "/tmp:rw,noexec,nosuid,size=4m",
                "-v",
                &mount,
            ],
            &[IMAGE],
            &[
                ("GEWY_SNMP_OUT", dir.to_str().unwrap()),
                ("GEWY_SNMP_ORIGIN", origin),
            ],
            "GEWY_SNMP_NET",
            "snmp::isolated",
        );
        assert_eq!(exit, 0);
        let report: Value =
            serde_json::from_slice(&fs::read(dir.join("summary.json")).unwrap()).unwrap();
        products[origin] = report["product"].clone();
        if origin == "workspace" {
            cases = report["cases"].clone();
        } else {
            assert_eq!(cases, report["cases"], "{origin} differs from workspace");
        }
    }
    let summary = json!({"schema_version":1,"arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "image":IMAGE,"config_sha256":hash(config.as_bytes()),"products":products,
        "common_cases":cases, "full_packet_match":true, "raw_packet_facts_private":true,
        "marker_outside_packet_facts":false});
    assert!(!exposes_fixture(&summary.to_string()));
    fs::write(
        root.join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}
