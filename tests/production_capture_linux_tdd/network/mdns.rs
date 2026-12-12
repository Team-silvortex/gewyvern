//! Real Avahi on an isolated link. The receiving socket never sends a question.
use super::*;
use crate::http_status::until;
use std::net::Ipv4Addr;
use std::os::unix::{net::UnixStream, process::CommandExt};

const PUBLISHER: &str = "gw-avahi.local";
const LOOKUP: &str = "gw-missing.local";
const ENTRIES: [&str; 3] = ["query", "probe", "response"];

fn word(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes(b[at..at + 2].try_into().unwrap())
}

// Decode only records emitted by our private peer, including compressed names.
fn name(b: &[u8], at: &mut usize) -> String {
    let mut pos = *at;
    let mut jumped = false;
    let mut labels = Vec::new();
    for _ in 0..128 {
        let n = usize::from(b[pos]);
        if n & 0xc0 == 0xc0 {
            if !jumped {
                *at = pos + 2;
            }
            let target = usize::from(word(b, pos) & 0x3fff);
            assert!(target < pos);
            pos = target;
            jumped = true;
        } else {
            assert!(n < 64);
            pos += 1;
            if n == 0 {
                if !jumped {
                    *at = pos;
                }
                return labels.join(".");
            }
            labels.push(std::str::from_utf8(&b[pos..pos + n]).unwrap());
            pos += n;
        }
    }
    panic!("excessive DNS name depth")
}

fn kind(b: &[u8]) -> &'static str {
    let mut at = 12;
    let mut host_question = false;
    let mut missing_question = false;
    let [qd, an, ns, ar] = [4, 6, 8, 10].map(|i| word(b, i));
    for _ in 0..qd {
        let q = name(b, &mut at);
        let ty = word(b, at);
        host_question |= q == PUBLISHER && ty == 255;
        missing_question |= q == LOOKUP && ty == 1;
        at += 4;
    }
    let mut proposed = false;
    let mut announced = false;
    for (section, count) in [an, ns, ar].into_iter().enumerate() {
        for _ in 0..count {
            let rr = name(b, &mut at);
            let len = usize::from(word(b, at + 8));
            let data = &b[at + 10..at + 10 + len];
            if rr == PUBLISHER && word(b, at) == 1 && data == [192, 0, 2, 1] {
                proposed |= section == 1;
                announced |= section == 0;
            }
            at += 10 + len;
        }
    }
    assert_eq!(at, b.len());
    match (
        word(b, 2) >> 15,
        host_question,
        proposed,
        announced,
        missing_question,
    ) {
        (0, true, true, _, _) => "probe",
        (1, _, _, true, _) => "announcement",
        (0, _, false, _, true) if ns == 0 => "ordinary",
        _ => "other",
    }
}

#[test]
#[ignore = "internal passive receiver in the owned peer namespace"]
fn wire() {
    enter_worker_network();
    let dir = PathBuf::from(std::env::var_os("GW_MDNS_OUT").unwrap());
    let lookup = std::env::var("GW_MDNS_LOOKUP").unwrap() == "true";
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 5353)).unwrap();
    socket
        .join_multicast_v4(&Ipv4Addr::new(224, 0, 0, 251), &Ipv4Addr::new(192, 0, 2, 2))
        .unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    fs::write(dir.join("wire-ready"), []).unwrap();
    let mut packets = Vec::new();
    let mut buf = [0; 9000];
    for _ in 0..64 {
        let (n, src) = socket.recv_from(&mut buf).unwrap();
        assert_eq!(src, "192.0.2.1:5353".parse().unwrap());
        let observed = kind(&buf[..n]);
        packets.push(buf[..n].to_vec());
        if observed == if lookup { "ordinary" } else { "announcement" } {
            fs::write(dir.join("wire.json"), serde_json::to_vec(&packets).unwrap()).unwrap();
            return;
        }
    }
    panic!("expected Avahi datagram not received");
}

fn daemon(dir: &Path, namespace: &str, scope: &Scope) -> Process {
    Process(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "network::mdns::avahi_worker",
                "--nocapture",
            ])
            .env("GW_NET_SCOPE", &scope.0)
            .env("GW_NET_NAMESPACE", namespace)
            .env("GW_MDNS_OUT", dir)
            .stderr(fs::File::create(dir.join("avahi.log")).unwrap())
            .spawn()
            .unwrap(),
    )
}

#[test]
#[ignore = "internal isolated daemon launcher"]
fn avahi_worker() {
    enter_worker_network();
    // Never cover /run or /etc/avahi in an inherited mount namespace.
    assert_eq!(unsafe { libc::unshare(libc::CLONE_NEWNS) }, 0);
    assert!(
        Command::new("mount")
            .args(["--make-rprivate", "/"])
            .status()
            .unwrap()
            .success()
    );
    let dir = PathBuf::from(std::env::var_os("GW_MDNS_OUT").unwrap());
    let run = dir.join("private-run/avahi-daemon");
    let etc = dir.join("avahi-etc");
    fs::create_dir_all(&run).unwrap();
    assert!(
        Command::new("chown")
            .arg("avahi:avahi")
            .arg(&run)
            .status()
            .unwrap()
            .success()
    );
    fs::create_dir_all(etc.join("services")).unwrap();
    fs::write(etc.join("hosts"), []).unwrap();
    fs::write(etc.join("avahi-daemon.conf"), "[server]\nhost-name=gw-avahi\nuse-ipv4=yes\nuse-ipv6=no\nallow-interfaces=peer0\nenable-dbus=no\n[wide-area]\nenable-wide-area=no\n[publish]\npublish-hinfo=no\npublish-workstation=no\npublish-domain=no\n").unwrap();
    for (source, destination) in [(dir.join("private-run"), "/run"), (etc, "/etc/avahi")] {
        assert!(
            Command::new("mount")
                .arg("--bind")
                .arg(source)
                .arg(destination)
                .status()
                .unwrap()
                .success()
        );
    }
    let err = Command::new("setpriv")
        .args([
            "--reuid",
            "avahi",
            "--regid",
            "avahi",
            "--clear-groups",
            "--no-new-privs",
            "/usr/sbin/avahi-daemon",
            "--no-drop-root",
            "--no-chroot",
            "--no-rlimits",
            "--debug",
        ])
        .exec();
    panic!("could not start Avahi: {err}");
}

fn run_case(
    product: &CaptureProduct,
    dir: &Path,
    entry: &str,
    lookup: bool,
    sender: bool,
) -> Value {
    fs::create_dir(dir).unwrap();
    let net = Network::new();
    let scope = |side: &str| {
        let p = Path::new("/sys/fs/cgroup").join(format!(
            "gewyvern-production-test-netns-mdns-{side}-{}",
            std::process::id()
        ));
        fs::create_dir(&p).unwrap();
        Scope(p)
    };
    let a = scope("a");
    let b = scope("b");
    let mut avahi = lookup.then(|| daemon(dir, &net.0[0], &a));
    if let Some(p) = &mut avahi {
        until(|| {
            let log = fs::read_to_string(dir.join("avahi.log")).unwrap();
            assert!(p.0.try_wait().unwrap().is_none(), "{log}");
            log.contains("Server startup complete")
        });
    }
    let scope = if sender { &a } else { &b };
    let cap = dir.join("capture");
    let mut capture = product.start_entry(
        scope,
        5353,
        &cap,
        "mdns",
        entry,
        &["--capture-seconds", "25"],
    );
    ready(&mut capture, &cap);
    let mut receiver = Process(
        Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "network::mdns::wire", "--nocapture"])
            .env("GW_NET_SCOPE", &b.0)
            .env("GW_NET_NAMESPACE", &net.0[1])
            .env("GW_MDNS_OUT", dir)
            .env("GW_MDNS_LOOKUP", lookup.to_string())
            .spawn()
            .unwrap(),
    );
    until(|| dir.join("wire-ready").exists());
    let _request = if lookup {
        let mut sock = UnixStream::connect(dir.join("private-run/avahi-daemon/socket")).unwrap();
        writeln!(sock, "RESOLVE-HOSTNAME-IPV4 {LOOKUP}").unwrap();
        Some(sock)
    } else {
        avahi = Some(daemon(dir, &net.0[0], &a));
        None
    };
    assert!(
        wait(&mut receiver, 15).success(),
        "{}",
        fs::read_to_string(dir.join("avahi.log")).unwrap()
    );
    signal(&capture, libc::SIGTERM);
    let exit = wait(&mut capture, 10);
    assert!(exit.success());
    detached(scope);
    drop(avahi);
    let s = snapshot(&cap);
    assert!(s.final_accounted && !s.incomplete && !s.has_loss());
    let bundle = export(&cap);
    let wire: Vec<Vec<u8>> =
        serde_json::from_slice(&fs::read(dir.join("wire.json")).unwrap()).unwrap();
    let mut counts = BTreeMap::new();
    for p in &wire {
        *counts.entry(kind(p)).or_insert(0u32) += 1;
    }
    let wanted = match (entry, lookup) {
        ("probe", false) => Some(("probe", "send_probe")),
        ("probe", true) => None,
        ("query", true) => Some(("ordinary", "send_query")),
        ("query", false) => Some(("announcement", "receive_response")),
        ("response", false) => Some(("announcement", "receive_answer")),
        _ => unreachable!(),
    };
    let mut phases = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for f in &bundle.facts {
        let FactKind::PacketMeta(p) = &f.kind else {
            panic!("non-packet evidence")
        };
        assert_eq!(
            (p.l3_proto, p.l4_proto, p.local_port, p.remote_port),
            (0x0800, 17, Some(5353), Some(5353))
        );
        let prefix: Vec<_> = (0..p.payload_bytes.len())
            .map(|i| p.payload_bytes[&(i as u16)])
            .collect();
        for packet in &wire {
            if packet[..packet.len().min(128)] != prefix {
                continue;
            }
            let class = kind(packet);
            seen.insert(class);
            for stage in bundle
                .program_flows
                .iter()
                .flat_map(|flow| &flow.stages)
                .filter(|st| st.at == f.id)
            {
                if let Some(phase) = stage.phase.as_deref() {
                    assert_eq!(
                        p.dir == gewyvern::ledger::PacketDir::Egress,
                        phase.starts_with("send_"),
                        "{phase}"
                    );
                    phases.insert((class, phase.to_owned()));
                }
            }
        }
    }
    let ir: Vec<_> = bundle
        .protocol_ir
        .iter()
        .map(|ir| ir.operation.as_str())
        .collect();
    let expect_ir = !(entry == "probe" && lookup || entry == "query" && !lookup);
    let expected_ir = format!("mdns_{entry}");
    assert_eq!(
        ir,
        if expect_ir {
            vec![expected_ir.as_str()]
        } else {
            vec![]
        },
        "wire={counts:?} seen={seen:?} phases={phases:?}"
    );
    assert_eq!(
        phases,
        wanted
            .into_iter()
            .map(|(class, phase)| (class, phase.to_owned()))
            .collect()
    );
    if lookup {
        assert!(seen.contains("ordinary"));
    } else {
        assert!(seen.contains("announcement") && seen.contains("probe"));
    }
    json!({"entry":entry,"scenario":if lookup {"ordinary_lookup"} else {"startup"},"scope":if sender {"publisher"} else {"passive_peer"},
        "wire_datagrams":counts,"cli_matched":s.kernel.matched,"observed_wire_classes":seen,"matched_phases":phases,"protocol_ir":ir,
        "cli_exit":exit.code(),"detached":true,"final_accounted":s.final_accounted,
        "probe_counts_qd_ns":wire.iter().find(|p|kind(p)=="probe").map(|p|[word(p,4),word(p,8)]),"loss":false})
}

fn output_directory() -> PathBuf {
    assert_eq!(unsafe { libc::geteuid() }, 0);
    let out =
        PathBuf::from(std::env::var_os("GEWY_MDNS_OUT").expect("new private absolute directory"));
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    out
}

fn campaign(product: &CaptureProduct, out: &Path, origin: &str) {
    let cli_version = product.checked_version();
    let package_hashes: BTreeMap<_, _> = ENTRIES
        .into_iter()
        .map(|entry| {
            let path = product.registry.join("mdns").join(entry).join("main.gewy");
            (entry, hash(&fs::read(path).unwrap()))
        })
        .collect();
    let cases: Vec<_> = [
        ("probe", false, true),
        ("probe", true, true),
        ("query", true, true),
        ("query", false, false),
        ("response", false, false),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (entry, lookup, sender))| {
        run_case(product, &out.join(i.to_string()), entry, lookup, sender)
    })
    .collect();
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&json!({"schema_version":1,"ok":true,"production_cli":true,
        "kernel":command_version(Path::new("uname"),"-r"),"arch":std::env::consts::ARCH,"avahi":command_version(Path::new("/usr/sbin/avahi-daemon"),"--version"),
        "cli_origin":origin,"cli_version":cli_version,"package_main_sha256":package_hashes,
        "cli_sha256":hash(&fs::read(&product.cli).unwrap()),"cases":cases}))
        .unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "requires root, avahi-daemon, util-linux, iproute2 and cgroup BPF on Linux"]
fn avahi_ipv4() {
    campaign(
        &CaptureProduct::workspace(),
        &output_directory(),
        "workspace",
    );
}

#[test]
#[ignore = "requires verified DEB/RPM payloads plus the Avahi Linux lab"]
fn packaged_avahi_ipv4() {
    let root = PathBuf::from(std::env::var_os("GEWY_MDNS_PACKAGES").unwrap());
    assert!(root.is_absolute());
    let out = output_directory();
    for (family, pin) in [
        ("deb", "GEWY_MDNS_DEB_SHA256"),
        ("rpm", "GEWY_MDNS_RPM_SHA256"),
    ] {
        let dir = out.join(family);
        fs::create_dir(&dir).unwrap();
        let product = CaptureProduct::stage_package(
            &root.join(family),
            &std::env::var(pin).expect(pin),
            &dir,
            "mdns",
            &ENTRIES,
        );
        campaign(&product, &dir, family);
        fs::remove_file(product.cli).unwrap();
    }
}
