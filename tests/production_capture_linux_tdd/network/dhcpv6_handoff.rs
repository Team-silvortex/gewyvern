//! The collector sees the client socket; only the independent broker databases can prove adoption.
use super::*;

const A: [u8; 10] = [0, 3, 0, 1, 2, 0, 0, 0, 0, 10];
const B: [u8; 10] = [0, 3, 0, 1, 2, 0, 0, 0, 0, 11];

#[path = "dhcpv6_fanout.rs"]
mod fanout;
#[path = "dhcpv6_held.rs"]
mod held;
#[path = "dhcpv6_return.rs"]
mod returning;

pub(super) struct DualBinding {
    addr: [u8; 16],
    expiries: [u64; 2],
    case: Case,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Peer {
    A,
    B,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReplyOrder {
    OldFirst,
    NewFirst,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SocketCase {
    Concurrent,
    ReopenSameXid,
    ReopenFreshXid,
    ReopenSettled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    Once,
    Retry,
    NextRenew(ReplyOrder),
    Sockets(SocketCase),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Adopt,
    Decline,
    ReturnSelectB,
    ReturnSelectA,
    BothRebind,
    BothThenRenew(Peer),
    HeldRenew(Held),
}

impl Case {
    fn returning(self) -> bool {
        matches!(
            self,
            Self::ReturnSelectB
                | Self::ReturnSelectA
                | Self::BothRebind
                | Self::BothThenRenew(_)
                | Self::HeldRenew(_)
        )
    }

    const WORKERS: &[(Self, &'static str, u8)] = &[
        (Self::Adopt, "handoff-accept", 18),
        (Self::Decline, "handoff-decline", 19),
        (Self::ReturnSelectB, "handoff-return-select-b", 20),
        (Self::ReturnSelectA, "handoff-return-select-a", 21),
        (Self::BothRebind, "handoff-return-both-rebind", 22),
        (
            Self::BothThenRenew(Peer::A),
            "handoff-both-then-renew-a",
            23,
        ),
        (
            Self::BothThenRenew(Peer::B),
            "handoff-both-then-renew-b",
            24,
        ),
        (Self::HeldRenew(Held::Once), "handoff-late-reply-b", 25),
        (Self::HeldRenew(Held::Retry), "handoff-renew-retry-b", 26),
        (
            Self::HeldRenew(Held::NextRenew(ReplyOrder::OldFirst)),
            "handoff-next-renew-b",
            27,
        ),
        (
            Self::HeldRenew(Held::NextRenew(ReplyOrder::NewFirst)),
            "handoff-new-first-b",
            28,
        ),
        (
            Self::HeldRenew(Held::Sockets(SocketCase::Concurrent)),
            "handoff-socket-collision",
            29,
        ),
        (
            Self::HeldRenew(Held::Sockets(SocketCase::ReopenSameXid)),
            "handoff-reopen-same-xid",
            30,
        ),
        (
            Self::HeldRenew(Held::Sockets(SocketCase::ReopenFreshXid)),
            "handoff-reopen-fresh-xid",
            31,
        ),
        (
            Self::HeldRenew(Held::Sockets(SocketCase::ReopenSettled)),
            "handoff-reopen-settled",
            32,
        ),
    ];

    fn worker_name(self) -> &'static str {
        Self::WORKERS
            .iter()
            .find(|(case, _, _)| *case == self)
            .expect("unregistered handoff case")
            .1
    }

    pub(super) fn from_worker(name: &str) -> Option<(Self, u8)> {
        Self::WORKERS
            .iter()
            .find(|(_, n, _)| *n == name)
            .map(|&(case, _, tag)| (case, tag))
    }
}

#[test]
fn handoff_worker_identities_round_trip() {
    let mut tags = BTreeSet::new();
    for &(case, name, tag) in Case::WORKERS {
        assert!(tag > 17 && tags.insert(tag));
        assert_eq!(case.worker_name(), name);
        assert!(Case::from_worker(name) == Some((case, tag)));
    }
    assert!(Case::from_worker("unknown").is_none());
}

pub(super) fn exercise(
    case: Case,
    client: &[u8],
    addr: [u8; 16],
    granting_server: &[u8],
    exchange: &mut impl FnMut(u8, u8, Option<u8>, &[u8]) -> Vec<u8>,
) -> Option<DualBinding> {
    let dir = PathBuf::from(std::env::var_os("GW_DHCP6_HANDOFF").unwrap());
    let a = dir.join("A.leases");
    let b = dir.join("B.leases");
    assert_eq!(granting_server, A);
    let a_expiry = wait_binding_in(&a, client, addr, |e| e.is_some()).unwrap();
    fs::write(dir.join("a-bound"), []).unwrap();
    until(|| dir.join("b-online").is_file());
    wait_binding_in(&b, client, addr, |e| e.is_none());
    fs::copy(&b, dir.join("B.before")).unwrap();
    if case.returning() {
        // Make the original expiry observably older than B's new binding.
        thread::sleep(Duration::from_millis(1200));
    }

    let reply = exchange(6, 6, Some(7), &rebind_options(addr));
    assert_eq!(option(&reply, 2), Some(&B[..]));
    let granted = option(&reply, 3).is_some_and(|ia| option(&ia[12..], 5).is_some());
    assert_eq!(granted, case != Case::Decline);
    if granted {
        assert_eq!(address(&reply).0, addr);
    } else {
        assert_eq!(&option(&reply, 13).expect("Rebind status")[..2], &[0, 2]);
    }
    let first = wait_binding_in(&b, client, addr, |e| e.is_some() == granted);
    fs::copy(&b, dir.join("B.after-rebind")).unwrap();
    if case.returning() {
        let b_expiry = first.expect("B adopted the same IA before A returns");
        assert!(b_expiry > a_expiry);
        if matches!(
            case,
            Case::BothRebind | Case::BothThenRenew(_) | Case::HeldRenew(_)
        ) {
            return Some(DualBinding {
                addr,
                expiries: [a_expiry, b_expiry],
                case,
            });
        }
        returning::renew(&dir, client, addr, [a_expiry, b_expiry], case, exchange);
        return None;
    }

    // Lease files have whole-second resolution. Require a real extension, not a repeated ACK.
    if first.is_some() {
        thread::sleep(Duration::from_millis(1200));
    }
    let renewed = exchange(5, 5, Some(7), &binding_options(&B, addr));
    assert_eq!(option(&renewed, 2), Some(&B[..]));
    let last = if let Some(before) = first {
        assert_eq!(address(&renewed).0, addr);
        wait_binding_in(&b, client, addr, |e| e.is_some_and(|after| after > before))
    } else {
        let ia = option(&renewed, 3).expect("Renew IA_NA");
        assert_eq!(&ia[..4], &IAID);
        assert_eq!(
            &option(&ia[12..], 13).expect("Renew IA status")[..2],
            &[0, 3]
        );
        assert!(option(&ia[12..], 5).is_none());
        wait_binding_in(&b, client, addr, |e| e.is_none())
    };
    assert_eq!(
        wait_binding_in(&a, client, addr, |e| e.is_some()),
        Some(a_expiry)
    );
    let observation = json!({
        "granting_peer": "A", "responding_peer": "B", "different_server_ids": granting_server != B,
        "b_binding_before": false, "b_binding_after_rebind": first.is_some(),
        "rebind_result": if granted { "same_address_positive_lifetimes" } else { "NoAddrsAvail" },
        "directed_renew_result": if last.is_some() { "same_binding_expiry_advanced" } else { "IA_NoBinding" },
        "b_binding_after_renew": last.is_some(), "stopped_a_binding_unchanged": true
    });
    fs::write(
        dir.join("server-checks.json"),
        serde_json::to_vec_pretty(&observation).unwrap(),
    )
    .unwrap();
    None
}

fn topology() -> Network {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let mut net = Network(Vec::new());
    for role in ["client", "a", "b", "switch"] {
        let name = format!("gewyvern-udp-handoff-{role}-{}-{nonce}", std::process::id());
        ip(&["netns", "add", &name]);
        net.0.push(name);
    }
    let switch = &net.0[3];
    ip(&[
        "-n",
        switch,
        "link",
        "add",
        "br0",
        "type",
        "bridge",
        "mcast_snooping",
        "0",
    ]);
    ip(&["-n", switch, "link", "set", "br0", "up"]);
    for (i, ns) in net.0[..3].iter().enumerate() {
        let port = format!("port{i}");
        ip(&[
            "-n", switch, "link", "add", &port, "type", "veth", "peer", "name", "peer0", "netns",
            ns,
        ]);
        ip(&["-n", switch, "link", "set", &port, "master", "br0"]);
        ip(&["-n", switch, "link", "set", &port, "up"]);
        ip(&["-n", ns, "link", "set", "lo", "up"]);
        ip(&["-n", ns, "link", "set", "peer0", "addrgenmode", "none"]);
        for prefix in ["fe80::", "fd00:6765:7779::"] {
            ip(&[
                "-n",
                ns,
                "-6",
                "addr",
                "add",
                &format!("{prefix}{}/64", i + 1),
                "dev",
                "peer0",
                "nodad",
            ]);
        }
        ip(&["-n", ns, "link", "set", "peer0", "up"]);
    }
    net
}

fn listening(ns: &str) -> bool {
    let out = Command::new("ip")
        .args([
            "netns", "exec", ns, "ss", "-H", "-lun6", "sport", "=", ":547",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    !out.stdout.is_empty()
}

fn broker(ns: &str, dir: &Path, role: &str, duid: &[u8], authoritative: bool) -> Process {
    let path = dir.join(format!("{role}.leases"));
    let id = duid
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":");
    // Seed only a distinct server identity, never a client binding or the other peer's file.
    use std::io::Write as _;
    let mut fresh = fs::File::create_new(&path).unwrap();
    writeln!(fresh, "duid {id}").unwrap();
    drop(fresh);
    launch_broker(ns, &path, &dir.join(format!("{role}.log")), authoritative)
}

fn launch_broker(ns: &str, path: &Path, log: &Path, authoritative: bool) -> Process {
    let mut cmd = Command::new("ip");
    cmd.args([
        "netns",
        "exec",
        ns,
        "/usr/sbin/dnsmasq",
        "--keep-in-foreground",
        "--conf-file=/dev/null",
        "--no-resolv",
        "--no-hosts",
        "--port=0",
        "--bind-interfaces",
        "--interface=peer0",
        "--pid-file=",
        "--log-facility=-",
        "--dhcp-range=fd00:6765:7779::100,fd00:6765:7779::10f,64,5m",
    ])
    .arg(format!("--dhcp-leasefile={}", path.display()));
    if authoritative {
        cmd.arg("--dhcp-authoritative");
    }
    let mut proc = Process(cmd.stderr(fs::File::create(log).unwrap()).spawn().unwrap());
    until(|| {
        assert!(
            proc.0.try_wait().unwrap().is_none(),
            "{}",
            fs::read_to_string(log).unwrap()
        );
        listening(ns)
    });
    proc
}

fn run(dir: &Path, case: Case) {
    let entry = if matches!(case, Case::ReturnSelectA | Case::ReturnSelectB) {
        "renew"
    } else {
        "rebind"
    };
    run_entry(dir, case, entry);
}

fn run_entry(dir: &Path, case: Case, entry: &str) {
    fs::create_dir(dir).unwrap();
    let mut net = topology();
    let scope_path = PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-netns-handoff-{}",
        std::process::id()
    ));
    fs::create_dir(&scope_path).unwrap();
    let scope = Scope(scope_path.clone());
    let mut a = broker(&net.0[1], dir, "A", &A, false);
    assert!(!listening(&net.0[2]));
    let capture_dir = dir.join("capture");
    let start_capture = || {
        let mut capture = start_udp_entry(
            &scope,
            547,
            &capture_dir,
            "dhcpv6",
            entry,
            &["--capture-seconds", "40"],
        );
        ready(&mut capture, &capture_dir);
        capture
    };
    let held = matches!(case, Case::HeldRenew(_));
    // Each CLI exclusively owns its attachment scope. Both observe this one child socket.
    let prefix_scope = held.then(|| {
        let child = Scope(scope.0.join("gewyvern-production-test-netns-held-client"));
        fs::create_dir(&child.0).unwrap();
        child
    });
    let mid_scope = matches!(
        case,
        Case::HeldRenew(Held::Retry | Held::NextRenew(_) | Held::Sockets(_))
    )
    .then(|| {
        let child = Scope(
            prefix_scope
                .as_ref()
                .unwrap()
                .0
                .join("gewyvern-production-test-netns-retry-client"),
        );
        fs::create_dir(&child.0).unwrap();
        child
    });
    let followup = held || matches!(case, Case::BothThenRenew(_));
    let dual_wire = fanout::wire(case);
    let dual = dual_wire.is_some();
    let mut capture = (!dual).then(&start_capture);
    let oracle = dir.join("oracle.json");
    let mut worker = Process(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "network::dhcpv6::client",
                "--nocapture",
            ])
            .env(
                "GW_NET_SCOPE",
                &mid_scope
                    .as_ref()
                    .or(prefix_scope.as_ref())
                    .unwrap_or(&scope)
                    .0,
            )
            .env("GW_NET_NAMESPACE", &net.0[0])
            .env("GW_DHCP6_CASE", case.worker_name())
            .env("GW_DHCP6_ORACLE", &oracle)
            .env("GW_DHCP6_HANDOFF", dir)
            .spawn()
            .unwrap(),
    );
    until(|| {
        assert!(worker.0.try_wait().unwrap().is_none());
        dir.join("a-bound").is_file()
    });
    signal(&a, libc::SIGTERM);
    assert!(wait(&mut a, 5).success());
    assert!(!listening(&net.0[1]));
    let old_db = fs::read(dir.join("A.leases")).unwrap();
    let mut b = broker(&net.0[2], dir, "B", &B, case != Case::Decline);
    fs::write(dir.join("b-online"), []).unwrap();
    let mut peer_counts = None;
    if case.returning() {
        peer_counts = Some(returning::restart_and_measure(
            dir,
            &net,
            &old_db,
            &mut worker,
            &mut b,
            case,
            || {
                if dual {
                    capture = Some(start_capture());
                }
                if let Case::HeldRenew(mode) = case {
                    held::measure_prefix(
                        dir,
                        &net,
                        prefix_scope.as_ref().unwrap(),
                        mid_scope.as_ref(),
                        mode,
                    );
                } else {
                    fs::write(dir.join("both-online"), []).unwrap();
                }
            },
        ));
    } else {
        assert!(wait(&mut worker, 15).success());
        assert_eq!(old_db, fs::read(dir.join("A.leases")).unwrap());
    }
    let mut capture = capture.unwrap();
    signal(&capture, libc::SIGTERM);
    assert!(wait(&mut capture, 10).success());
    detached(&scope);
    if let Some(child) = &prefix_scope {
        detached(child);
    }
    if let Some(child) = &mid_scope {
        detached(child);
    }
    let status = snapshot(&capture_dir);
    assert!(
        status.final_accounted && status.reconciles() && !status.incomplete && !status.has_loss()
    );
    assert_eq!(
        status.kernel.matched,
        dual_wire.map_or(8, |w| w.len() as u64)
    );
    let bundle = export(&capture_dir);
    let expected: Vec<Packet> = serde_json::from_slice(&fs::read(oracle).unwrap()).unwrap();
    if let Some(w) = dual_wire {
        // The private oracle spans acquisition and takeover. This CLI starts at both-online.
        assert_eq!(expected.len(), 6 + w.len());
        if let Case::HeldRenew(Held::Sockets(socket_case)) = case {
            check_ordered_packets(&bundle, &expected[6..]);
            held::sockets::check_attribution(&bundle, socket_case);
        } else {
            check_packets(&bundle, &expected[6..]);
        }
        fanout::check_wire(&bundle, entry, w);
    } else {
        check_packets(&bundle, &expected);
    }
    let wire: Vec<_> = bundle
        .facts
        .iter()
        .map(|f| match &f.kind {
            FactKind::PacketMeta(p) => p.payload_byte0.unwrap(),
            _ => unreachable!(),
        })
        .collect();
    if !dual {
        assert_eq!(wire, [1, 2, 3, 7, 6, 7, 5, 7]);
    }
    let phases: Vec<_> = bundle
        .program_flows
        .iter()
        .flat_map(|f| &f.stages)
        .filter_map(|s| s.phase.as_deref())
        .collect();
    if !dual {
        let wanted: &[&str] = if case.returning() {
            &[
                "receive_reply",
                "receive_reply",
                "send_renew",
                "receive_reply",
            ]
        } else {
            &[
                "receive_reply",
                "send_rebind",
                "receive_reply",
                "receive_reply",
            ]
        };
        assert_eq!(phases, wanted);
    }
    let ops: Vec<_> = bundle
        .protocol_ir
        .iter()
        .map(|i| i.operation.as_str())
        .collect();
    let wanted: &[&str] = match (case, entry) {
        (Case::HeldRenew(Held::Sockets(SocketCase::ReopenSameXid)), _) => &[],
        (_, "renew") => &["dhcpv6_renew"],
        _ => &["dhcpv6_rebind"],
    };
    assert_eq!(ops, wanted);
    if case.returning() && !dual {
        let stages: Vec<_> = bundle
            .program_flows
            .iter()
            .flat_map(|f| &f.stages)
            .filter(|s| s.phase.is_some())
            .map(|s| s.at)
            .collect();
        assert_eq!(stages, [3, 5, 6, 7].map(|idx| bundle.facts[idx].id));
    }
    let checks: Value =
        serde_json::from_slice(&fs::read(dir.join("server-checks.json")).unwrap()).unwrap();
    signal(&b, libc::SIGTERM);
    assert!(wait(&mut b, 5).success());
    drop(mid_scope);
    drop(prefix_scope);
    drop(scope);
    assert!(!scope_path.exists());
    let names = net.0.clone();
    net.remove();
    assert!(
        names
            .iter()
            .all(|n| !Path::new("/run/netns").join(n).exists())
    );
    let result = json!({"b_authoritative":case != Case::Decline,"a_stopped_before_b_started":true,
        "wire":wire,"cli_phases":phases,"cli_operations":ops,"matched":status.kernel.matched,
        "loss_free":true,"server_checks":checks,"cleaned":true});
    let mut result = result;
    if let Some(counts) = peer_counts {
        result[if matches!(case, Case::HeldRenew(Held::Sockets(_))) {
            "both_online_renew_udp6_deltas"
        } else if followup {
            "both_online_rebind_and_renew_udp6_deltas"
        } else if dual {
            "both_online_rebind_udp6_deltas"
        } else {
            "both_online_renew_udp6_deltas"
        }] = counts;
    }
    fs::write(
        dir.join("result.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "Linux root/BPF, iproute2 bridge and DHCPv6 dnsmasq; GEWY_DHCP6_HANDOFF_OUT=fresh directory"]
fn production_cli_dhcpv6_handoff() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_HANDOFF_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    for (name, case) in [("adopt", Case::Adopt), ("decline", Case::Decline)] {
        run(&out.join(name), case);
    }
}
