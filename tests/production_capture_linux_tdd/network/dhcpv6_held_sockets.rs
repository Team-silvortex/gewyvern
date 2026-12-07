//! Distinguish a socket's lifetime at delivery from the request that caused a real reply.
use super::*;

pub(super) fn wire(case: SocketCase) -> &'static [(u8, [u8; 3])] {
    if case == SocketCase::ReopenFreshXid {
        &[(5, RENEW_XID), (5, NEXT_XID), (7, RENEW_XID), (7, NEXT_XID)]
    } else if case == SocketCase::ReopenSettled {
        &[
            (5, RENEW_XID),
            (7, RENEW_XID),
            (5, RENEW_XID),
            (7, RENEW_XID),
        ]
    } else {
        &[
            (5, RENEW_XID),
            (5, RENEW_XID),
            (7, RENEW_XID),
            (7, RENEW_XID),
        ]
    }
}
const SECOND_IP: &str = "fe80::11";

pub(in super::super) fn exchange(
    dir: &Path,
    old: UdpSocket,
    group: SocketAddr,
    old_cookie: u64,
    client: &[u8],
    binding: DualBinding,
    expected: &mut Vec<Packet>,
) {
    let SocketAddr::V6(group6) = group else {
        unreachable!()
    };
    let Case::HeldRenew(Held::Sockets(case)) = binding.case else {
        unreachable!()
    };
    let reopen = case != SocketCase::Concurrent;
    let SocketAddr::V6(old_local) = old.local_addr().unwrap() else {
        unreachable!()
    };
    let settled = case == SocketCase::ReopenSettled;
    let second_xid = if case == SocketCase::ReopenFreshXid {
        NEXT_XID
    } else {
        RENEW_XID
    };
    let opts = binding_options(&B, binding.addr);
    let first = client_message(5, RENEW_XID, client, &opts);
    let second = client_message(5, second_xid, client, &opts);
    assert_eq!(&first[4..], &second[4..]);
    assert_eq!(first == second, case != SocketCase::ReopenFreshXid);
    let send = |s: &UdpSocket, cookie, msg: &[u8], out: &mut Vec<Packet>| {
        assert_eq!(s.send_to(msg, group).unwrap(), msg.len());
        out.push(packet(cookie, s.local_addr().unwrap(), group, true, msg));
    };
    let receive = |s: &UdpSocket, cookie, xid, out: &mut Vec<Packet>| {
        let (role, peer, bytes) = fanout::reply(s, xid, client, binding.addr);
        assert_eq!(role, "B");
        out.push(packet(cookie, s.local_addr().unwrap(), peer, false, &bytes));
        bytes
    };
    send(&old, old_cookie, &first, expected);
    let settled_reply = settled.then(|| receive(&old, old_cookie, RENEW_XID, expected));
    let live_old = if reopen {
        drop(old);
        fs::write(dir.join("old-closed"), []).unwrap();
        None
    } else {
        Some(old)
    };
    until(|| dir.join("new-send-ready").is_file());
    let local = if reopen {
        old_local
    } else {
        SocketAddrV6::new(SECOND_IP.parse().unwrap(), 546, 0, group6.scope_id())
    };
    let (new, new_cookie) = client_socket(local);
    assert_eq!(
        new.local_addr().unwrap() == SocketAddr::V6(old_local),
        reopen
    );
    assert!(old_cookie != 0 && new_cookie != 0 && old_cookie != new_cookie);
    let start = expected.len();
    send(&new, new_cookie, &second, expected);
    let first_reply = if let Some(reply) = settled_reply {
        fs::write(
            dir.join("pending-oracle.json"),
            serde_json::to_vec(&expected[start..]).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("new-send-recorded"), []).unwrap();
        reply
    } else {
        let reply = if let Some(old) = &live_old {
            receive(old, old_cookie, RENEW_XID, expected)
        } else {
            receive(&new, new_cookie, RENEW_XID, expected)
        };
        fanout::quiet(&new);
        fs::write(
            dir.join("foreign-oracle.json"),
            serde_json::to_vec(&expected[start - 1..]).unwrap(),
        )
        .unwrap();
        fs::write(dir.join("got-foreign-reply"), []).unwrap();
        reply
    };
    until(|| dir.join("release-new").is_file());
    let second_reply = receive(&new, new_cookie, second_xid, expected);
    if let Some(old) = &live_old {
        fanout::quiet(old);
    }
    fanout::quiet(&new);
    fs::write(
        dir.join("local-oracle.json"),
        serde_json::to_vec(&expected[start..]).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("server-checks.json"), serde_json::to_vec_pretty(&json!({
        "distinct_socket_cookies":true, "same_endpoint":reopen, "old_closed_before_new_bind":reopen,
        "same_renew_bytes":first == second,"same_reply_bytes":first_reply == second_reply,
        "same_client_iaid_address":true,"reply_sources_and_duids":["B","B"],
        "old_reply_read_before_close":settled,
        "received_on":[if reopen && !settled {"new"} else {"old"},"new"]
    })).unwrap()).unwrap();
    fs::write(dir.join("got-local-reply"), []).unwrap();
}

fn check_flows(bundle: &ExportBundle, count: usize) {
    assert_eq!(bundle.flows.len(), count);
    assert_eq!(bundle.program_flows.len(), count);
    let mut sockets = BTreeSet::new();
    for flow in &bundle.flows {
        let facts = &flow.evidence.packet_facts;
        let cookies: BTreeSet<_> = facts
            .iter()
            .map(|id| {
                let f = bundle.facts.iter().find(|f| f.id == *id).unwrap();
                let FactKind::PacketMeta(p) = &f.kind else {
                    unreachable!()
                };
                p.sk_cookie.unwrap()
            })
            .collect();
        assert_eq!(cookies.len(), 1, "transport crossed socket boundary");
        assert!(sockets.insert(*cookies.first().unwrap()));
        let program = bundle
            .program_flows
            .iter()
            .find(|p| p.transport_flows == [flow.id])
            .unwrap();
        let stages: Vec<_> = program
            .stages
            .iter()
            .filter(|s| s.phase.is_some())
            .map(|s| s.at)
            .collect();
        assert_eq!(stages, *facts);
    }
}

pub(super) fn measure(
    dir: &Path,
    net: &Network,
    scope: &Scope,
    second_scope: &Scope,
    case: SocketCase,
) {
    let b = &net.0[2];
    if case == SocketCase::ReopenSettled {
        measure_settled(dir, net, scope, second_scope);
        return;
    }
    let reopen = case != SocketCase::Concurrent;
    if !reopen {
        ip(&[
            "-n",
            &net.0[0],
            "-6",
            "addr",
            "add",
            &format!("{SECOND_IP}/64"),
            "dev",
            "peer0",
            "nodad",
        ]);
    }
    gate(b);
    let foreign_path = dir.join("only-foreign-reply");
    let foreign = observer(scope, &foreign_path);
    fs::write(dir.join("both-online"), []).unwrap();
    until(|| depth(b) == 1);
    if reopen {
        until(|| dir.join("old-closed").is_file());
        assert_vacant(&net.0[0]);
        assert_eq!(depth(b), 1);
    }
    plug(b, "block"); // The late observer deliberately cannot see the older send.
    let local_path = dir.join("with-local-reply");
    let local = observer(second_scope, &local_path);
    fs::write(dir.join("new-send-ready"), []).unwrap();
    until(|| depth(b) == 2);
    plug(b, "release");
    until(|| dir.join("got-foreign-reply").is_file());
    assert_eq!(depth(b), 1);
    checkpoint(
        foreign,
        &foreign_path,
        &dir.join("foreign-oracle.json"),
        &wire(case)[..3],
        case == SocketCase::Concurrent,
    );
    let count = if reopen { 1 } else { 2 };
    let early = export(&foreign_path);
    check_flows(&early, 2);
    check_attribution(&early, case);
    assert_eq!(depth(b), 1);
    plug(b, "release_indefinite");
    fs::write(dir.join("release-new"), []).unwrap();
    until(|| dir.join("got-local-reply").is_file());
    assert_eq!(depth(b), 0);
    checkpoint(
        local,
        &local_path,
        &dir.join("local-oracle.json"),
        &wire(case)[1..],
        true,
    );
    let late = export(&local_path);
    check_flows(&late, count);
    assert!(
        !late
            .program_flows
            .iter()
            .flat_map(|f| &f.stages)
            .any(|s| s.reply_attribution_uncertain)
    );
}

fn assert_vacant(ns: &str) {
    let sockets = Command::new("ip")
        .args([
            "netns", "exec", ns, "ss", "-H", "-6", "-uan", "sport", "=", ":546",
        ])
        .output()
        .unwrap();
    assert!(
        sockets.status.success() && sockets.stdout.is_empty(),
        "client port was not vacated"
    );
}

fn measure_settled(dir: &Path, net: &Network, scope: &Scope, second_scope: &Scope) {
    let b = &net.0[2];
    let wire = wire(SocketCase::ReopenSettled);
    fs::write(dir.join("both-online"), []).unwrap();
    until(|| dir.join("old-closed").is_file());
    assert_vacant(&net.0[0]);

    // Neither nested observer sees the already-qualified old Renew.
    let pending_path = dir.join("new-send-only");
    let pair_path = dir.join("new-pair-only");
    gate(b);
    let pending = observer(scope, &pending_path);
    let pair = observer(second_scope, &pair_path);
    fs::write(dir.join("new-send-ready"), []).unwrap();
    until(|| dir.join("new-send-recorded").is_file() && depth(b) == 1);
    checkpoint(
        pending,
        &pending_path,
        &dir.join("pending-oracle.json"),
        &wire[2..3],
        false,
    );
    check_flows(&export(&pending_path), 1);
    assert_eq!(depth(b), 1);
    plug(b, "release_indefinite");
    fs::write(dir.join("release-new"), []).unwrap();
    until(|| dir.join("got-local-reply").is_file());
    assert_eq!(depth(b), 0);
    checkpoint(
        pair,
        &pair_path,
        &dir.join("local-oracle.json"),
        &wire[2..],
        true,
    );
    let bundle = export(&pair_path);
    check_flows(&bundle, 1);
    assert!(
        !bundle
            .program_flows
            .iter()
            .flat_map(|f| &f.stages)
            .any(|s| s.reply_attribution_uncertain)
    );
}

pub(in super::super) fn check_attribution(bundle: &ExportBundle, case: SocketCase) {
    if case == SocketCase::ReopenSettled {
        check_flows(bundle, 2);
        let cookies: Vec<_> = bundle
            .facts
            .iter()
            .map(|f| {
                let FactKind::PacketMeta(p) = &f.kind else {
                    unreachable!()
                };
                p.sk_cookie.unwrap()
            })
            .collect();
        assert_eq!(cookies.len(), 4);
        assert_eq!(cookies[0], cookies[1]);
        assert_ne!(cookies[0], cookies[2]);
        assert_eq!(cookies[2], cookies[3]);
    }
    let endpoints: Vec<_> = bundle
        .facts
        .iter()
        .map(|f| {
            let FactKind::PacketMeta(p) = &f.kind else {
                unreachable!()
            };
            p.dhcpv6_endpoint.expect("missing client endpoint tag")
        })
        .collect();
    assert_eq!(endpoints[0] == endpoints[1], case != SocketCase::Concurrent);
    assert_eq!(endpoints[2], endpoints[0]);
    if endpoints.len() == 4 {
        assert_eq!(endpoints[3], endpoints[1]);
    }
    let marked: BTreeSet<_> = bundle
        .program_flows
        .iter()
        .flat_map(|p| &p.stages)
        .filter(|s| s.reply_attribution_uncertain)
        .map(|s| s.at)
        .collect();
    let expected = bundle.facts[2..]
        .iter()
        .filter(|_| case == SocketCase::ReopenSameXid)
        .map(|f| f.id)
        .collect();
    assert_eq!(marked, expected);
}

#[test]
#[ignore = "Linux root/BPF, dnsmasq and tc plug/flower; GEWY_DHCP6_SOCKETS_OUT=fresh directory"]
fn production_cli_dhcpv6_same_xid_separate_sockets() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_SOCKETS_OUT").unwrap());
    assert!(out.is_absolute());
    run_entry(
        &out,
        Case::HeldRenew(Held::Sockets(SocketCase::Concurrent)),
        "renew",
    );
}

#[test]
#[ignore = "Linux root/BPF, dnsmasq and tc plug/flower; GEWY_DHCP6_REOPEN_OUT=fresh directory"]
fn production_cli_dhcpv6_same_endpoint_reopened() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_REOPEN_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    for (name, case) in [
        ("same-xid", SocketCase::ReopenSameXid),
        ("fresh-xid", SocketCase::ReopenFreshXid),
    ] {
        run_entry(
            &out.join(name),
            Case::HeldRenew(Held::Sockets(case)),
            "renew",
        );
    }
}

#[test]
#[ignore = "Linux root/BPF, dnsmasq and tc plug/flower; GEWY_DHCP6_SETTLED_OUT=fresh directory"]
fn production_cli_dhcpv6_reopen_after_settled_renew() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_SETTLED_OUT").unwrap());
    assert!(out.is_absolute());
    run_entry(
        &out,
        Case::HeldRenew(Held::Sockets(SocketCase::ReopenSettled)),
        "renew",
    );
}
