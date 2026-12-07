//! A multicast Rebind and optional directed Renew on the original client socket.
use super::*;
use gewyvern::ledger::PacketDir;

pub(super) const XID: [u8; 3] = [0xb7, 0x26, 0x06];
pub(super) const RENEW_XID: [u8; 3] = [0xb7, 0x26, 0x05];

pub(super) fn reply(
    socket: &UdpSocket,
    xid: [u8; 3],
    client: &[u8],
    addr: [u8; 16],
) -> (&'static str, SocketAddr, Vec<u8>) {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buf = [0; 2048];
    let (n, peer) = socket.recv_from(&mut buf).unwrap();
    assert!((4..buf.len()).contains(&n) && peer.port() == 547);
    assert_eq!(&buf[..4], &[7, xid[0], xid[1], xid[2]]);
    let (role, id) = if peer.ip() == "fe80::2".parse::<std::net::IpAddr>().unwrap() {
        ("A", A)
    } else {
        assert_eq!(peer.ip(), "fe80::3".parse::<std::net::IpAddr>().unwrap());
        ("B", B)
    };
    let opts = &buf[4..n];
    assert_eq!(option(opts, 1), Some(client));
    assert_eq!(option(opts, 2), Some(&id[..]));
    assert_eq!(address(opts).0, addr);
    (role, peer, buf[..n].to_vec())
}

pub(super) fn quiet(socket: &UdpSocket) {
    socket
        .set_read_timeout(Some(Duration::from_millis(600)))
        .unwrap();
    let err = socket
        .recv_from(&mut [0u8; 2048])
        .expect_err("unexpected extra datagram");
    assert!(matches!(
        err.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    ));
}

impl DualBinding {
    pub(in super::super) fn multicast(
        self,
        socket: UdpSocket,
        group: SocketAddr,
        cookie: u64,
        client: &[u8],
        expected: &mut Vec<Packet>,
    ) {
        let dir = PathBuf::from(std::env::var_os("GW_DHCP6_HANDOFF").unwrap());
        fs::write(dir.join("b-adopted"), []).unwrap();
        until(|| dir.join("both-online").is_file());
        let labels = ["A", "B"];
        let db = |i: usize| dir.join(format!("{}.leases", labels[i]));
        let before = [0, 1].map(|i| {
            let end = wait_binding_in(&db(i), client, self.addr, |e| e.is_some()).unwrap();
            fs::copy(db(i), dir.join(format!("{}.before-rebind", labels[i]))).unwrap();
            end
        });
        assert_eq!(before, self.expiries);
        if matches!(self.case, Case::HeldRenew(Held::Sockets(_))) {
            held::sockets::exchange(&dir, socket, group, cookie, client, self, expected);
            return;
        }
        let socket = &socket;
        // Allow whole-second lease expiry updates to be visible even for the newer B binding.
        thread::sleep(Duration::from_millis(1200));
        let msg = client_message(6, XID, client, &rebind_options(self.addr));
        assert!(option(&msg[4..], 2).is_none());
        let local = socket.local_addr().unwrap();
        assert_eq!(socket.send_to(&msg, group).unwrap(), msg.len());
        expected.push(packet(cookie, local, group, true, &msg));

        if matches!(self.case, Case::HeldRenew(_)) {
            held::client(&dir, socket, group, cookie, client, self, expected);
            return;
        }
        let mut replies = Vec::new();
        for _ in 0..2 {
            let (role, peer, bytes) = reply(socket, XID, client, self.addr);
            assert!(!replies.contains(&role), "duplicate reply from {role}");
            replies.push(role);
            expected.push(packet(cookie, local, peer, false, &bytes));
        }
        quiet(socket);
        let after = [0, 1].map(|i| {
            let end = wait_binding_in(&db(i), client, self.addr, |e| {
                e.is_some_and(|v| v > before[i])
            })
            .unwrap();
            fs::copy(db(i), dir.join(format!("{}.after-rebind", labels[i]))).unwrap();
            end
        });
        let mut checks = json!({"reply_arrival_order":replies,"same_client_iaid_address":true,
            "same_xid":true,"server_identifier_in_request":false,"extra_datagrams_in_600ms":0,
            "a_expiry_delta_seconds":after[0]-before[0],"b_expiry_delta_seconds":after[1]-before[1]});
        if let Case::BothThenRenew(selected) = self.case {
            let i = usize::from(selected == Peer::B);
            thread::sleep(Duration::from_millis(1200));
            let msg = client_message(
                5,
                RENEW_XID,
                client,
                &binding_options(&[A, B][i], self.addr),
            );
            assert_eq!(option(&msg[4..], 2), Some(&[A, B][i][..]));
            assert_eq!(socket.send_to(&msg, group).unwrap(), msg.len());
            expected.push(packet(cookie, local, group, true, &msg));
            let (role, peer, bytes) = reply(socket, RENEW_XID, client, self.addr);
            assert_eq!(role, labels[i]);
            expected.push(packet(cookie, local, peer, false, &bytes));
            quiet(socket);
            let delta = [0, 1].map(|j| {
                let end = wait_binding_in(&db(j), client, self.addr, |e| {
                    e.is_some_and(|end| j != i || end > after[j])
                })
                .unwrap();
                if j != i {
                    assert_eq!(end, after[j], "unselected lease expiry changed");
                }
                fs::copy(db(j), dir.join(format!("{}.after-renew", labels[j]))).unwrap();
                end - after[j]
            });
            checks["renew"] = json!({"selected":labels[i],"reply_source_and_duid":role,
                "a_expiry_delta_seconds":delta[0],"b_expiry_delta_seconds":delta[1],
                "extra_datagrams_in_600ms":0});
        }
        fs::write(
            dir.join("server-checks.json"),
            serde_json::to_vec_pretty(&checks).unwrap(),
        )
        .unwrap();
    }
}

pub(super) fn wire(case: Case) -> Option<&'static [(u8, [u8; 3])]> {
    const SEQUENTIAL: &[(u8, [u8; 3])] =
        &[(6, XID), (7, XID), (7, XID), (5, RENEW_XID), (7, RENEW_XID)];
    match case {
        Case::BothRebind => Some(&SEQUENTIAL[..3]),
        Case::BothThenRenew(_) => Some(SEQUENTIAL),
        Case::HeldRenew(mode) => Some(held::wire(mode)),
        _ => None,
    }
}

pub(super) fn check_wire(bundle: &ExportBundle, entry: &str, wire: &[(u8, [u8; 3])]) {
    let n = wire.len();
    assert_eq!(bundle.facts.len(), n);
    assert_eq!(
        bundle
            .facts
            .iter()
            .map(|f| f.id)
            .collect::<BTreeSet<_>>()
            .len(),
        n
    );
    let mut visible = Vec::new();
    for (f, &(kind, xid)) in bundle.facts.iter().zip(wire) {
        let FactKind::PacketMeta(p) = &f.kind else {
            unreachable!()
        };
        let dir = if kind == 7 {
            PacketDir::Ingress
        } else {
            PacketDir::Egress
        };
        match (kind, entry) {
            (7, _) => visible.push(("receive_reply", f.id)),
            (5, "renew") => visible.push(("send_renew", f.id)),
            (6, "rebind") => visible.push(("send_rebind", f.id)),
            _ => {}
        }
        assert_eq!(p.dir, dir);
        assert_eq!(
            p.payload_prefix4,
            Some(u32::from_be_bytes([kind, xid[0], xid[1], xid[2]]))
        );
    }
    // Program flows group stages by transport, not by cross-socket arrival time.
    let mut covered = BTreeSet::new();
    for flow in &bundle.program_flows {
        let [id] = flow.transport_flows.as_slice() else {
            panic!("expected a single transport per DHCPv6 program flow")
        };
        let transport = bundle.flows.iter().find(|t| t.id == *id).unwrap();
        let expected: Vec<_> = visible
            .iter()
            .copied()
            .filter(|(_, id)| transport.evidence.packet_facts.contains(id))
            .collect();
        let stages: Vec<_> = flow
            .stages
            .iter()
            .filter_map(|s| s.phase.as_deref().map(|p| (p, s.at)))
            .collect();
        assert_eq!(stages, expected);
        for (_, id) in stages {
            assert!(covered.insert(id), "phase assigned to two transports");
        }
    }
    assert_eq!(covered.len(), visible.len());
}

#[test]
#[ignore = "Linux root/BPF, bridge, DHCPv6 dnsmasq; GEWY_DHCP6_FANOUT_OUT=fresh directory"]
fn production_cli_dhcpv6_two_replies() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_FANOUT_OUT").unwrap());
    assert!(out.is_absolute());
    run(&out, Case::BothRebind);
}

#[test]
#[ignore = "Linux root/BPF, bridge, DHCPv6 dnsmasq; GEWY_DHCP6_FOLLOWUP_OUT=fresh directory"]
fn production_cli_dhcpv6_renew_after_two_replies() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_FOLLOWUP_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    for (label, peer) in [("a", Peer::A), ("b", Peer::B)] {
        for entry in ["rebind", "renew"] {
            run_entry(
                &out.join(format!("select-{label}-{entry}")),
                Case::BothThenRenew(peer),
                entry,
            );
        }
    }
}
