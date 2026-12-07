//! A real dnsmasq in an isolated veth namespace; the lease is never installed.
use super::*;
use crate::http_status::until;
use std::net::{Ipv6Addr, SocketAddrV6};

#[path = "dhcpv6_handoff.rs"]
mod handoff;

const IAID: [u8; 4] = [0, 0, 0, 9];
fn tlv(bytes: &mut Vec<u8>, code: u16, value: &[u8]) {
    bytes.extend(code.to_be_bytes());
    bytes.extend(u16::try_from(value.len()).unwrap().to_be_bytes());
    bytes.extend(value);
}

fn option(mut bytes: &[u8], target: u16) -> Option<&[u8]> {
    let mut found = None;
    while !bytes.is_empty() {
        assert!(bytes.len() >= 4);
        let code = u16::from_be_bytes(bytes[..2].try_into().unwrap());
        let len = usize::from(u16::from_be_bytes(bytes[2..4].try_into().unwrap()));
        let (value, rest) = bytes[4..].split_at(len);
        if code == target {
            assert!(found.replace(value).is_none(), "duplicate option {code}");
        }
        bytes = rest;
    }
    found
}

fn success(opts: &[u8]) {
    if let Some(status) = option(opts, 13) {
        assert_eq!(status.get(..2), Some(&[0, 0][..]));
    }
}

fn address(opts: &[u8]) -> ([u8; 16], &[u8]) {
    success(opts);
    let ia = option(opts, 3).unwrap();
    assert_eq!(&ia[..4], &IAID);
    success(&ia[12..]);
    let addr = option(&ia[12..], 5).unwrap();
    let ip = <[u8; 16]>::try_from(&addr[..16]).unwrap();
    let low = "fd00:6765:7779::100".parse::<Ipv6Addr>().unwrap().octets();
    let high = "fd00:6765:7779::10f".parse::<Ipv6Addr>().unwrap().octets();
    assert!((low..=high).contains(&ip));
    let preferred = u32::from_be_bytes(addr[16..20].try_into().unwrap());
    let valid = u32::from_be_bytes(addr[20..24].try_into().unwrap());
    assert!(preferred > 0 && preferred <= valid);
    success(&addr[24..]);
    (ip, ia)
}

fn check_info(opts: &[u8]) {
    success(opts);
    assert!(option(opts, 3).is_none());
    let dns = "fd00:6765:7779::2".parse::<Ipv6Addr>().unwrap().octets();
    assert_eq!(option(opts, 23), Some(&dns[..]));
}

// Read the private broker's binding, not the product export. A missing or
// empty database is not evidence for a successful removal.
fn check_binding(duid: &[u8], ip: [u8; 16], present: bool) {
    wait_binding(duid, ip, |expiry| expiry.is_some() == present);
}

fn wait_binding(duid: &[u8], ip: [u8; 16], accept: impl Fn(Option<u64>) -> bool) -> Option<u64> {
    wait_binding_in(
        Path::new(&std::env::var_os("GW_DHCP6_LEASES").unwrap()),
        duid,
        ip,
        accept,
    )
}

fn wait_binding_in(
    path: &Path,
    duid: &[u8],
    ip: [u8; 16],
    accept: impl Fn(Option<u64>) -> bool,
) -> Option<u64> {
    let duid = duid
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":");
    let ip = Ipv6Addr::from(ip);
    let mut expiry = None;
    until(|| {
        let db = fs::read_to_string(path).unwrap();
        if !db.lines().any(|line| line.starts_with("duid ")) {
            return false;
        }
        expiry = db.lines().find_map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            (fields.len() == 5
                && fields[1] == "9"
                && fields[2].parse::<Ipv6Addr>() == Ok(ip)
                && fields[4] == duid)
                .then(|| fields[0].parse().expect("numeric lease expiry"))
        });
        accept(expiry)
    });
    expiry
}

fn binding_options(server: &[u8], ip: [u8; 16]) -> Vec<u8> {
    let mut opts = Vec::new();
    tlv(&mut opts, 2, server);
    opts.extend(rebind_options(ip));
    opts
}

fn rebind_options(ip: [u8; 16]) -> Vec<u8> {
    let mut ia = vec![0; 12];
    ia[..4].copy_from_slice(&IAID);
    let mut addr = [0; 24];
    addr[..16].copy_from_slice(&ip);
    tlv(&mut ia, 5, &addr);
    let mut opts = Vec::new();
    tlv(&mut opts, 3, &ia);
    opts
}

fn check_release_reply(opts: &[u8], server: &[u8], no_binding: bool) {
    assert_eq!(option(opts, 2), Some(server));
    let code = |value: &[u8]| u16::from_be_bytes(value[..2].try_into().unwrap());
    assert_eq!(option(opts, 13).map(code), Some(0), "top-level status");
    if no_binding {
        let ia = option(opts, 3).expect("IA_NA for the missing binding");
        assert_eq!(&ia[..4], &IAID);
        assert_eq!(option(&ia[12..], 13).map(code), Some(3), "IA NoBinding");
    } else if let Some(ia) = option(opts, 3) {
        assert_eq!(&ia[..4], &IAID);
        success(&ia[12..]);
    }
}

fn client_message(kind: u8, xid: [u8; 3], duid: &[u8], options: &[u8]) -> Vec<u8> {
    client_message_elapsed(kind, xid, duid, options, 0)
}

fn client_message_elapsed(
    kind: u8,
    xid: [u8; 3],
    duid: &[u8],
    options: &[u8],
    elapsed_cs: u16,
) -> Vec<u8> {
    let mut bytes = vec![kind];
    bytes.extend(xid);
    tlv(&mut bytes, 1, duid);
    tlv(&mut bytes, 8, &elapsed_cs.to_be_bytes());
    if kind != 8 {
        tlv(&mut bytes, 6, &[0, 23]);
    }
    bytes.extend(options);
    bytes
}

fn client_socket(local: SocketAddrV6) -> (UdpSocket, u64) {
    let sock = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP)).unwrap();
    sock.set_only_v6(true).unwrap();
    sock.set_multicast_if_v6(local.scope_id()).unwrap();
    sock.bind(&SocketAddr::V6(local).into()).unwrap();
    let cookie = sock.cookie().unwrap();
    let socket = UdpSocket::from(sock);
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    (socket, cookie)
}

#[test]
#[ignore = "internal client inside the owned namespace and cgroup"]
fn client() {
    let index = enter_worker_network();
    let case = std::env::var("GW_DHCP6_CASE").unwrap();
    let endpoint = |ip: &str, port| SocketAddrV6::new(ip.parse().unwrap(), port, 0, index);
    let local = endpoint("fe80::1", 546);
    let group = endpoint("ff02::1:2", 547);
    let (socket, cookie) = client_socket(local);
    let mut expected = Vec::new();
    let mut fanout = None;
    let tag = match case.as_str() {
        "solicit" => 1,
        "request" => 2,
        "info-only" => 3,
        "info-then-request" => 4,
        "unanswered-then-info" => 5,
        "unanswered-then-recovery" => 6,
        "no-release" => 7,
        "release-absent-server" => 8,
        "release-twice" => 9,
        "renew-valid" => 10,
        "renew-after-release" => 11,
        "request-only-under-renew" => 12,
        "renew-absent-then-info" => 13,
        "rebind-valid" => 14,
        "rebind-after-release" => 15,
        "renew-only-under-rebind" => 16,
        "rebind-with-server-id-then-info" => 17,
        "handoff-accept" => 18,
        "handoff-decline" => 19,
        "handoff-return-select-b" => 20,
        "handoff-return-select-a" => 21,
        "handoff-return-both-rebind" => 22,
        "handoff-both-then-renew-a" => 23,
        "handoff-both-then-renew-b" => 24,
        "handoff-late-reply-b" => 25,
        "handoff-renew-retry-b" => 26,
        "handoff-next-renew-b" => 27,
        "handoff-new-first-b" => 28,
        "handoff-socket-collision" => 29,
        "handoff-reopen-same-xid" => 30,
        "handoff-reopen-fresh-xid" => 31,
        "handoff-reopen-settled" => 32,
        _ => panic!("unregistered DHCPv6 client fixture: {case}"),
    };
    let duid = [0, 3, 0, 1, 2, 0, 0, 0, 0, tag];
    let mut exchange = |kind: u8, serial: u8, reply: Option<u8>, options: &[u8]| {
        let xid = [tag, 0x4d, serial];
        let bytes = client_message(kind, xid, &duid, options);
        if kind == 6 {
            assert_eq!(
                option(&bytes[4..], 2).is_some(),
                case == "rebind-with-server-id-then-info"
            );
        }
        assert_eq!(socket.send_to(&bytes, group).unwrap(), bytes.len());
        expected.push(packet(cookie, local.into(), group.into(), true, &bytes));
        let Some(reply) = reply else {
            return Vec::new();
        };
        let mut buf = [0; 2048];
        let (n, peer) = socket.recv_from(&mut buf).unwrap();
        assert!(peer.is_ipv6() && peer.port() == 547 && n < buf.len());
        if case.starts_with("handoff-") {
            let source =
                if matches!(kind, 1 | 3) || (kind == 5 && case == "handoff-return-select-a") {
                    "fe80::2"
                } else {
                    "fe80::3"
                };
            assert_eq!(peer.ip(), source.parse::<std::net::IpAddr>().unwrap());
        }
        assert_eq!(buf[0], reply);
        assert_eq!(buf[1..4], xid);
        let opts = &buf[4..n];
        assert_eq!(option(opts, 1), Some(&duid[..]));
        assert!(!option(opts, 2).unwrap().is_empty());
        expected.push(packet(cookie, local.into(), peer, false, &buf[..n]));
        let opts = opts.to_vec();
        if kind == 5 && case.starts_with("handoff-return-") {
            assert_eq!(option(&opts, 2), option(options, 2));
            let dir = PathBuf::from(std::env::var_os("GW_DHCP6_HANDOFF").unwrap());
            let observed = if peer.ip() == "fe80::2".parse::<std::net::IpAddr>().unwrap() {
                "A"
            } else {
                "B"
            };
            socket
                .set_read_timeout(Some(Duration::from_millis(600)))
                .unwrap();
            let err = socket
                .recv_from(&mut buf)
                .expect_err("unexpected second datagram after Renew");
            assert!(matches!(
                err.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ));
            fs::write(dir.join("renew-source"), observed).unwrap();
        }
        opts
    };
    if matches!(case.as_str(), "info-only" | "info-then-request") {
        check_info(&exchange(11, 11, Some(7), &[]));
    }
    if case != "info-only" {
        let mut ask = Vec::new();
        let mut ia = [0; 12];
        ia[..4].copy_from_slice(&IAID);
        tlv(&mut ask, 3, &ia);
        let offer = exchange(1, 1, Some(2), &ask);
        let (offered, ia) = address(&offer);
        if case != "solicit" {
            let server = option(&offer, 2).unwrap();
            let request = |server_id: &[u8]| {
                let mut opts = Vec::new();
                tlv(&mut opts, 2, server_id);
                tlv(&mut opts, 3, ia);
                opts
            };
            if matches!(
                case.as_str(),
                "unanswered-then-info" | "unanswered-then-recovery"
            ) {
                // Select an absent server so only the subsequent Information-request gets a Reply.
                let absent = [0, 3, 0, 1, 2, 0xff, 0, 0, 0, 1];
                assert_ne!(server, &absent);
                exchange(3, 4, None, &request(&absent));
                check_info(&exchange(11, 11, Some(7), &[]));
            }
            if case != "unanswered-then-info" {
                let reply = exchange(3, 3, Some(7), &request(server));
                assert_eq!(option(&reply, 2), Some(server));
                assert_eq!(address(&reply).0, offered);
                match case.as_str() {
                    name if name.starts_with("handoff-") => {
                        fanout = handoff::exercise(
                            handoff::Case::from_worker(name).unwrap(),
                            &duid,
                            offered,
                            server,
                            &mut exchange,
                        );
                    }
                    "renew-valid" | "rebind-valid" | "renew-only-under-rebind" => {
                        let before = wait_binding(&duid, offered, |t| t.is_some()).unwrap();
                        // dnsmasq persists whole-second expiry times.
                        std::thread::sleep(Duration::from_millis(1200));
                        let answer = if case == "rebind-valid" {
                            exchange(6, 6, Some(7), &rebind_options(offered))
                        } else {
                            exchange(5, 5, Some(7), &binding_options(server, offered))
                        };
                        assert_eq!(option(&answer, 2), Some(server));
                        assert_eq!(address(&answer).0, offered);
                        wait_binding(&duid, offered, |t| t.is_some_and(|end| end > before));
                    }
                    "renew-after-release" | "rebind-after-release" => {
                        check_binding(&duid, offered, true);
                        check_release_reply(
                            &exchange(8, 8, Some(7), &binding_options(server, offered)),
                            server,
                            false,
                        );
                        check_binding(&duid, offered, false);
                        if case == "rebind-after-release" {
                            let answer = exchange(6, 6, Some(7), &rebind_options(offered));
                            assert_eq!(option(&answer, 2), Some(server));
                            assert_eq!(
                                &option(&answer, 13).expect("Rebind status")[..2],
                                &[0, 2],
                                "NoAddrsAvail"
                            );
                            if let Some(ia) = option(&answer, 3) {
                                assert_eq!(&ia[..4], &IAID);
                                assert!(option(&ia[12..], 5).is_none());
                            }
                        } else {
                            let answer = exchange(5, 5, Some(7), &binding_options(server, offered));
                            assert_eq!(option(&answer, 2), Some(server));
                            let ia = option(&answer, 3).expect("Renew IA_NA");
                            assert_eq!(&ia[..4], &IAID);
                            assert_eq!(
                                &option(&ia[12..], 13).expect("Renew IA status")[..2],
                                &[0, 3]
                            );
                            assert!(option(&ia[12..], 5).is_none());
                        }
                        check_binding(&duid, offered, false);
                    }
                    "renew-absent-then-info" => {
                        let absent = [0, 3, 0, 1, 2, 0xff, 0, 0, 0, 1];
                        assert_ne!(server, &absent);
                        exchange(5, 5, None, &binding_options(&absent, offered));
                        check_info(&exchange(11, 11, Some(7), &[]));
                    }
                    "rebind-with-server-id-then-info" => {
                        // Unlike Renew, a Rebind selecting a server is invalid.
                        exchange(6, 6, None, &binding_options(server, offered));
                        check_info(&exchange(11, 11, Some(7), &[]));
                    }
                    _ => {}
                }
                if matches!(
                    case.as_str(),
                    "no-release" | "release-absent-server" | "release-twice"
                ) {
                    check_binding(&duid, offered, true);
                    match case.as_str() {
                        "release-absent-server" => {
                            let absent = [0, 3, 0, 1, 2, 0xff, 0, 0, 0, 1];
                            assert_ne!(server, &absent);
                            exchange(8, 8, None, &binding_options(&absent, offered));
                            check_info(&exchange(11, 11, Some(7), &[]));
                            check_binding(&duid, offered, true);
                        }
                        "release-twice" => {
                            let opts = binding_options(server, offered);
                            check_release_reply(&exchange(8, 8, Some(7), &opts), server, false);
                            check_binding(&duid, offered, false);
                            check_release_reply(&exchange(8, 9, Some(7), &opts), server, true);
                            check_binding(&duid, offered, false);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    if let Some(binding) = fanout {
        binding.multicast(socket, group.into(), cookie, &duid, &mut expected);
    }
    fs::write(
        std::env::var_os("GW_DHCP6_ORACLE").unwrap(),
        serde_json::to_vec(&expected).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "Linux root/BPF, iproute2, dnsmasq with DHCPv6; GEWY_DHCP6_OUT=fresh directory"]
fn production_cli_dhcpv6() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let mut net = Network::new();
    for (i, ns) in net.0.iter().enumerate() {
        ip(&[
            "-n",
            ns,
            "-6",
            "addr",
            "add",
            &format!("fe80::{}/64", i + 1),
            "dev",
            "peer0",
            "nodad",
        ]);
    }
    let path = PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-netns-dhcp6-{}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    let scope = Scope(path);
    let mut broker = Process(
        Command::new("ip")
            .args([
                "netns",
                "exec",
                &net.0[1],
                "/usr/sbin/dnsmasq",
                "--keep-in-foreground",
                "--conf-file=/dev/null",
                "--no-hosts",
                "--no-resolv",
                "--port=0",
                "--bind-interfaces",
                "--interface=peer0",
                "--pid-file=",
                "--log-facility=-",
                "--dhcp-range=fd00:6765:7779::100,fd00:6765:7779::10f,64,5m",
                "--dhcp-option=option6:dns-server,[fd00:6765:7779::2]",
            ])
            .arg(format!(
                "--dhcp-leasefile={}",
                out.join("private.leases").display()
            ))
            .stderr(fs::File::create(out.join("dnsmasq.log")).unwrap())
            .spawn()
            .unwrap(),
    );
    until(|| {
        assert!(
            broker.0.try_wait().unwrap().is_none(),
            "{}",
            fs::read_to_string(out.join("dnsmasq.log")).unwrap()
        );
        let result = Command::new("ip")
            .args([
                "netns", "exec", &net.0[1], "ss", "-H", "-lun6", "sport", "=", ":547",
            ])
            .output()
            .unwrap();
        result.status.success() && !result.stdout.is_empty()
    });
    for (case, entry, types) in [
        ("solicit", "solicit", &[1, 2][..]),
        ("request", "request", &[1, 2, 3, 7][..]),
        ("info-only", "request", &[11, 7][..]),
        ("info-then-request", "request", &[11, 7, 1, 2, 3, 7][..]),
        ("unanswered-then-info", "request", &[1, 2, 3, 11, 7][..]),
        (
            "unanswered-then-recovery",
            "request",
            &[1, 2, 3, 11, 7, 3, 7][..],
        ),
        ("no-release", "release", &[1, 2, 3, 7][..]),
        (
            "release-absent-server",
            "release",
            &[1, 2, 3, 7, 8, 11, 7][..],
        ),
        ("release-twice", "release", &[1, 2, 3, 7, 8, 7, 8, 7][..]),
        ("request-only-under-renew", "renew", &[1, 2, 3, 7][..]),
        (
            "renew-absent-then-info",
            "renew",
            &[1, 2, 3, 7, 5, 11, 7][..],
        ),
        ("renew-valid", "renew", &[1, 2, 3, 7, 5, 7][..]),
        ("renew-only-under-rebind", "rebind", &[1, 2, 3, 7, 5, 7][..]),
        ("rebind-valid", "rebind", &[1, 2, 3, 7, 6, 7][..]),
        (
            "rebind-after-release",
            "rebind",
            &[1, 2, 3, 7, 8, 7, 6, 7][..],
        ),
        (
            "rebind-with-server-id-then-info",
            "rebind",
            &[1, 2, 3, 7, 6, 11, 7][..],
        ),
        (
            "renew-after-release",
            "renew",
            &[1, 2, 3, 7, 8, 7, 5, 7][..],
        ),
    ] {
        let dir = out.join(case);
        let mut capture = start_udp_entry(
            &scope,
            547,
            &dir,
            "dhcpv6",
            entry,
            &["--capture-seconds", "30"],
        );
        ready(&mut capture, &dir);
        let oracle = dir.join("oracle.json");
        let mut worker = Process(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "network::dhcpv6::client",
                    "--nocapture",
                ])
                .env("GW_NET_SCOPE", &scope.0)
                .env("GW_NET_NAMESPACE", &net.0[0])
                .env("GW_DHCP6_CASE", case)
                .env("GW_DHCP6_ORACLE", &oracle)
                .env("GW_DHCP6_LEASES", out.join("private.leases"))
                .spawn()
                .unwrap(),
        );
        assert!(wait(&mut worker, 10).success(), "{case}");
        signal(&capture, libc::SIGTERM);
        assert!(wait(&mut capture, 10).success(), "{case}");
        detached(&scope);
        let status = snapshot(&dir);
        assert!(status.final_accounted && !status.incomplete && !status.has_loss());
        assert_eq!(status.kernel.matched, types.len() as u64);
        let bundle = export(&dir);
        let expected: Vec<Packet> = serde_json::from_slice(&fs::read(oracle).unwrap()).unwrap();
        check_packets(&bundle, &expected);
        let seen: Vec<_> = bundle
            .facts
            .iter()
            .map(|f| match &f.kind {
                FactKind::PacketMeta(p) => p.payload_byte0.unwrap(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(seen, types);
        let phases: Vec<_> = bundle
            .program_flows
            .iter()
            .flat_map(|f| &f.stages)
            .filter_map(|s| s.phase.as_deref())
            .collect();
        let wanted: &[_] = match case {
            "solicit" => &["send_solicit", "receive_advertise"],
            "request" | "unanswered-then-info" => &["send_request", "receive_reply"],
            "unanswered-then-recovery" => &[
                "send_request",
                "receive_reply",
                "send_request",
                "receive_reply",
            ],
            "info-then-request" => &["receive_reply", "send_request", "receive_reply"],
            "no-release" => &[],
            "release-absent-server" => &["send_release"],
            "release-twice" => &["send_release", "send_release"],
            "request-only-under-renew" => &["receive_reply"],
            "renew-only-under-rebind" => &["receive_reply", "receive_reply"],
            "rebind-valid" | "rebind-with-server-id-then-info" => {
                &["receive_reply", "send_rebind", "receive_reply"]
            }
            "rebind-after-release" => &[
                "receive_reply",
                "receive_reply",
                "send_rebind",
                "receive_reply",
            ],
            "renew-valid" | "renew-absent-then-info" => {
                &["receive_reply", "send_renew", "receive_reply"]
            }
            "renew-after-release" => &[
                "receive_reply",
                "receive_reply",
                "send_renew",
                "receive_reply",
            ],
            _ => &["receive_reply"],
        };
        assert_eq!(phases, wanted);
        assert_eq!(
            bundle
                .protocol_ir
                .iter()
                .any(|ir| ir.protocol == "dhcpv6" && ir.entry == entry),
            !matches!(
                case,
                "info-only"
                    | "unanswered-then-info"
                    | "no-release"
                    | "request-only-under-renew"
                    | "renew-absent-then-info"
                    | "renew-only-under-rebind"
                    | "rebind-with-server-id-then-info"
            )
        );
        fs::write(dir.join("result.json"),serde_json::to_vec_pretty(&json!({"case":case,"entry":entry,"wire_types":seen,
            "cli_phases":phases,"request_path":bundle.protocol_ir.iter().any(|ir|ir.operation=="dhcpv6_request"),
            "renew_exchange":bundle.protocol_ir.iter().any(|ir|ir.operation=="dhcpv6_renew"),
            "rebind_exchange":bundle.protocol_ir.iter().any(|ir|ir.operation=="dhcpv6_rebind"),
            "release_attempt":bundle.protocol_ir.iter().any(|ir|ir.operation=="dhcpv6_release"),"matched":status.kernel.matched})).unwrap()).unwrap();
    }
    drop(broker);
    let owned_names = net.0.clone();
    net.remove();
    assert!(
        owned_names
            .iter()
            .all(|n| !Path::new("/run/netns").join(n).exists())
    );
    let scope_path = scope.0.clone();
    drop(scope);
    assert!(!scope_path.exists());
}
