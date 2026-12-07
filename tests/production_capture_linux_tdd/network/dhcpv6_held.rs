//! Gate real dnsmasq replies at egress. All CLI observers see the same client socket.
use super::fanout::{RENEW_XID, XID};
use super::*;

#[path = "dhcpv6_held_reverse.rs"]
mod reverse;
#[path = "dhcpv6_held_sockets.rs"]
pub(super) mod sockets;

const NEXT_XID: [u8; 3] = [0xb7, 0x26, 0x15];

pub(super) fn wire(mode: Held) -> &'static [(u8, [u8; 3])] {
    match mode {
        Held::Sockets(case) => sockets::wire(case),
        Held::NextRenew(ReplyOrder::NewFirst) => &[
            (6, XID),
            (7, XID),
            (5, RENEW_XID),
            (7, XID),
            (5, RENEW_XID),
            (7, RENEW_XID),
            (5, NEXT_XID),
            (7, NEXT_XID),
            (7, RENEW_XID),
        ],
        Held::NextRenew(ReplyOrder::OldFirst) => &[
            (6, XID),
            (7, XID),
            (5, RENEW_XID),
            (7, XID),
            (5, RENEW_XID),
            (7, RENEW_XID),
            (5, NEXT_XID),
            (7, RENEW_XID),
            (7, NEXT_XID),
        ],
        Held::Retry => &[
            (6, XID),
            (7, XID),
            (5, RENEW_XID),
            (7, XID),
            (5, RENEW_XID),
            (7, RENEW_XID),
            (7, RENEW_XID),
        ],
        Held::Once => &[(6, XID), (7, XID), (5, RENEW_XID), (7, XID), (7, RENEW_XID)],
    }
}

pub(super) fn client(
    dir: &Path,
    socket: &UdpSocket,
    group: SocketAddr,
    cookie: u64,
    client: &[u8],
    binding: DualBinding,
    expected: &mut Vec<Packet>,
) {
    let local = socket.local_addr().unwrap();
    let addr = binding.addr;
    let Case::HeldRenew(mode) = binding.case else {
        unreachable!()
    };
    let retry = mode != Held::Once;
    let start = expected.len() - 1; // The measured Rebind is already in the socket oracle.
    let mut reply_peers = Vec::new();
    let mut reply_xids = Vec::new();
    let mut receive = |expected: &mut Vec<Packet>, xid, want| {
        let (role, peer, bytes) = fanout::reply(socket, xid, client, addr);
        assert_eq!(role, want);
        reply_peers.push(role);
        reply_xids.push(match xid {
            XID => "rebind",
            RENEW_XID => "renew",
            NEXT_XID => "next-renew",
            _ => unreachable!(),
        });
        expected.push(packet(cookie, local, peer, false, &bytes));
    };
    receive(expected, XID, "B");
    fs::write(dir.join("got-first-b"), []).unwrap();
    until(|| dir.join("b-gated").is_file());
    let renew = |expected: &mut Vec<Packet>, xid, elapsed| {
        let msg = client_message_elapsed(5, xid, client, &binding_options(&B, addr), elapsed);
        assert_eq!(option(&msg[4..], 2), Some(&B[..]));
        assert_eq!(option(&msg[4..], 8), Some(&elapsed.to_be_bytes()[..]));
        assert_eq!(socket.send_to(&msg, group).unwrap(), msg.len());
        expected.push(packet(cookie, local, group, true, &msg));
    };
    let first_send = std::time::Instant::now();
    renew(expected, RENEW_XID, 0);
    receive(expected, XID, "A");
    fanout::quiet(socket);
    let mut elapsed_cs = None;
    if retry {
        let elapsed = u16::try_from(first_send.elapsed().as_millis() / 10).unwrap();
        assert!(elapsed > 0);
        renew(expected, RENEW_XID, elapsed);
        elapsed_cs = Some(elapsed);
    }
    fs::write(
        dir.join("prefix-oracle.json"),
        serde_json::to_vec(&expected[start..]).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("got-late-a"), []).unwrap();
    let focused_start = expected.len();
    if retry {
        until(|| dir.join("first-b-released").is_file());
        receive(expected, RENEW_XID, "B");
        if let Held::NextRenew(order) = mode {
            renew(expected, NEXT_XID, 0);
            let new_first = order == ReplyOrder::NewFirst;
            receive(expected, if new_first { NEXT_XID } else { RENEW_XID }, "B");
            fanout::quiet(socket);
            fs::write(
                dir.join(if new_first {
                    "confirmed-oracle.json"
                } else {
                    "stale-oracle.json"
                }),
                serde_json::to_vec(&expected[focused_start..]).unwrap(),
            )
            .unwrap();
            fs::write(dir.join("got-first-followup"), []).unwrap();
        } else {
            fanout::quiet(socket);
            fs::write(
                dir.join("single-reply-oracle.json"),
                serde_json::to_vec(&expected[start..]).unwrap(),
            )
            .unwrap();
            fs::write(dir.join("got-one-renew-reply"), []).unwrap();
        }
    }
    until(|| dir.join("b-released").is_file());
    receive(
        expected,
        if mode == Held::NextRenew(ReplyOrder::OldFirst) {
            NEXT_XID
        } else {
            RENEW_XID
        },
        "B",
    );
    fanout::quiet(socket);
    if let Held::NextRenew(order) = mode {
        let new_first = order == ReplyOrder::NewFirst;
        if new_first {
            fs::write(
                dir.join("tail-oracle.json"),
                serde_json::to_vec(&expected[expected.len() - 1..]).unwrap(),
            )
            .unwrap();
        }
        fs::write(
            dir.join(if new_first {
                "completed-plus-stale-oracle.json"
            } else {
                "new-oracle.json"
            }),
            serde_json::to_vec(&expected[focused_start..]).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("got-last-followup"), []).unwrap();
    }
    let mut checks = json!({"reply_sources_and_duids":reply_peers,
        "reply_xids":reply_xids,"renew_server_identifier":"B",
        "client_iaid_address_match":true,"extra_datagrams_in_each_600ms":0});
    if let Some(elapsed) = elapsed_cs {
        checks["renew_elapsed_centiseconds"] = json!([0, elapsed]);
    }
    if matches!(mode, Held::NextRenew(_)) {
        checks["renew_elapsed_centiseconds"]
            .as_array_mut()
            .unwrap()
            .push(json!(0));
    }
    fs::write(
        dir.join("server-checks.json"),
        serde_json::to_vec_pretty(&checks).unwrap(),
    )
    .unwrap();
}

fn tc(ns: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new("ip")
        .args(["netns", "exec", ns, "tc"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "tc {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn gate(ns: &str) {
    // All normal traffic (including NDP) bypasses the plug. Only DHCPv6 replies enter band 3.
    tc(
        ns,
        &[
            "qdisc", "add", "dev", "peer0", "root", "handle", "1:", "prio", "bands", "3",
            "priomap", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0",
            "0",
        ],
    );
    add_plug(ns, "1:3", "30:", "2");
}

fn add_plug(ns: &str, band: &str, handle: &str, priority: &str) {
    tc(
        ns,
        &[
            "qdisc", "add", "dev", "peer0", "parent", band, "handle", handle, "plug", "limit",
            "65536",
        ],
    );
    tc(
        ns,
        &[
            "filter", "add", "dev", "peer0", "parent", "1:", "protocol", "ipv6", "pref", priority,
            "flower", "ip_proto", "udp", "src_port", "547", "dst_port", "546", "classid", band,
        ],
    );
}

fn depth(ns: &str) -> u64 {
    plug_depth(ns, "30:")
}

fn plug_depth(ns: &str, handle: &str) -> u64 {
    let stats: Vec<Value> =
        serde_json::from_slice(&tc(ns, &["-s", "-j", "qdisc", "show", "dev", "peer0"])).unwrap();
    let plug = stats
        .iter()
        .find(|q| q["kind"] == "plug" && q["handle"] == handle)
        .unwrap();
    assert_eq!(plug["drops"].as_u64(), Some(0));
    plug["qlen"].as_u64().unwrap()
}

fn plug(ns: &str, action: &str) {
    change_plug(ns, "1:3", "30:", action);
}

fn change_plug(ns: &str, band: &str, handle: &str, action: &str) {
    tc(
        ns,
        &[
            "qdisc", "change", "dev", "peer0", "parent", band, "handle", handle, "plug", action,
        ],
    );
}

fn observer(scope: &Scope, path: &Path) -> Process {
    let mut cli = start_udp_entry(
        scope,
        547,
        path,
        "dhcpv6",
        "renew",
        &["--capture-seconds", "40"],
    );
    ready(&mut cli, path);
    cli
}

fn checkpoint(mut cli: Process, path: &Path, oracle: &Path, wire: &[(u8, [u8; 3])], matched: bool) {
    signal(&cli, libc::SIGTERM);
    assert!(wait(&mut cli, 5).success());
    let status = snapshot(path);
    assert!(
        status.final_accounted && status.reconciles() && !status.incomplete && !status.has_loss()
    );
    assert_eq!(status.kernel.matched, wire.len() as u64);
    let bundle = export(path);
    let oracle: Vec<Packet> = serde_json::from_slice(&fs::read(oracle).unwrap()).unwrap();
    check_ordered_packets(&bundle, &oracle);
    fanout::check_wire(&bundle, "renew", wire);
    let operations: Vec<_> = bundle
        .protocol_ir
        .iter()
        .map(|ir| ir.operation.as_str())
        .collect();
    let wanted: &[&str] = if matched { &["dhcpv6_renew"] } else { &[] };
    assert_eq!(operations, wanted);
}

pub(super) fn measure_prefix(
    dir: &Path,
    net: &Network,
    scope: &Scope,
    mid_scope: Option<&Scope>,
    mode: Held,
) {
    let a = &net.0[1];
    let b = &net.0[2];
    if let Held::Sockets(case) = mode {
        sockets::measure(dir, net, scope, mid_scope.unwrap(), case);
        return;
    }
    let path = dir.join("before-release");
    let mid_path = dir.join("after-first-reply");
    let cli = observer(scope, &path);
    let mid = (mode == Held::Retry).then(|| observer(mid_scope.unwrap(), &mid_path));
    let retry = mode != Held::Once;
    let held = if retry { 2 } else { 1 };
    let expected = wire(mode);
    let prefix_len = if retry { 5 } else { 4 };
    gate(a);
    fs::write(dir.join("both-online"), []).unwrap();
    until(|| dir.join("got-first-b").is_file() && depth(a) == 1);
    gate(b);
    fs::write(dir.join("b-gated"), []).unwrap();
    until(|| depth(b) == 1);
    if retry {
        // Seal B's first reply in its own epoch before the client can retransmit.
        plug(b, "block");
    }
    assert_eq!(depth(a), 1);
    plug(a, "release_indefinite");
    until(|| dir.join("got-late-a").is_file());
    assert_eq!(depth(a), 0);
    until(|| depth(b) == held);

    // Freeze this observer before touching B's gate; the full observer remains attached.
    checkpoint(
        cli,
        &path,
        &dir.join("prefix-oracle.json"),
        &expected[..prefix_len],
        false,
    );
    assert_eq!(depth(b), held);
    if let Held::NextRenew(order) = mode {
        if order == ReplyOrder::NewFirst {
            reverse::measure(dir, b, scope, mid_scope.unwrap(), &expected[prefix_len..]);
        } else {
            measure_next(dir, b, scope, mid_scope.unwrap(), &expected[prefix_len..]);
        }
        return;
    }
    if let Some(mid) = mid {
        plug(b, "release");
        fs::write(dir.join("first-b-released"), []).unwrap();
        until(|| dir.join("got-one-renew-reply").is_file());
        assert_eq!(depth(b), 1);
        checkpoint(
            mid,
            &mid_path,
            &dir.join("single-reply-oracle.json"),
            &expected[..prefix_len + 1],
            true,
        );
        assert_eq!(depth(b), 1);
    }
    plug(b, "release_indefinite");
    fs::write(dir.join("b-released"), []).unwrap();
    until(|| depth(b) == 0);
}

fn measure_next(dir: &Path, b: &str, scope: &Scope, mid_scope: &Scope, expected: &[(u8, [u8; 3])]) {
    // These observers have never seen the old send. Its completed exchange cannot mask
    // a false positive for the new send in operation-kind IR.
    let stale_path = dir.join("new-with-old-reply");
    let new_path = dir.join("new-with-matching-reply");
    let stale = observer(scope, &stale_path);
    let new = observer(mid_scope, &new_path);
    plug(b, "release");
    until(|| depth(b) == 1);
    plug(b, "block"); // Seal the remaining old Reply before the client sends its new XID.
    fs::write(dir.join("first-b-released"), []).unwrap();
    until(|| depth(b) == 2);
    plug(b, "release");
    until(|| dir.join("got-first-followup").is_file());
    assert_eq!(depth(b), 1);
    checkpoint(
        stale,
        &stale_path,
        &dir.join("stale-oracle.json"),
        &expected[..3],
        false,
    );
    assert_eq!(depth(b), 1);
    plug(b, "release_indefinite");
    fs::write(dir.join("b-released"), []).unwrap();
    until(|| dir.join("got-last-followup").is_file());
    assert_eq!(depth(b), 0);
    checkpoint(new, &new_path, &dir.join("new-oracle.json"), expected, true);
}

#[test]
#[ignore = "Linux root/BPF, dnsmasq and tc plug/flower; GEWY_DHCP6_HELD_OUT=fresh directory"]
fn production_cli_dhcpv6_held_renew_reply() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_HELD_OUT").unwrap());
    assert!(out.is_absolute());
    run_entry(&out, Case::HeldRenew(Held::Once), "renew");
}

#[test]
#[ignore = "Linux root/BPF, dnsmasq and tc plug/flower; GEWY_DHCP6_RETRY_OUT=fresh directory"]
fn production_cli_dhcpv6_retry_before_renew_reply() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_RETRY_OUT").unwrap());
    assert!(out.is_absolute());
    run_entry(&out, Case::HeldRenew(Held::Retry), "renew");
}

#[test]
#[ignore = "Linux root/BPF, dnsmasq and tc plug/flower; GEWY_DHCP6_NEXT_OUT=fresh directory"]
fn production_cli_dhcpv6_next_renew_with_stale_retry() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_NEXT_OUT").unwrap());
    assert!(out.is_absolute());
    run_entry(
        &out,
        Case::HeldRenew(Held::NextRenew(ReplyOrder::OldFirst)),
        "renew",
    );
}
