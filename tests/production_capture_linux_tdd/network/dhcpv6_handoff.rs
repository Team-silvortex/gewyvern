//! The collector sees the client socket; only the independent broker databases can prove adoption.
use super::*;

const A: [u8; 10] = [0, 3, 0, 1, 2, 0, 0, 0, 0, 10];
const B: [u8; 10] = [0, 3, 0, 1, 2, 0, 0, 0, 0, 11];

pub(super) fn exercise(
    accept: bool,
    client: &[u8],
    addr: [u8; 16],
    granting_server: &[u8],
    exchange: &mut impl FnMut(u8, u8, Option<u8>, &[u8]) -> Vec<u8>,
) {
    let dir = PathBuf::from(std::env::var_os("GW_DHCP6_HANDOFF").unwrap());
    let a = dir.join("A.leases");
    let b = dir.join("B.leases");
    assert_eq!(granting_server, A);
    let a_expiry = wait_binding_in(&a, client, addr, |e| e.is_some()).unwrap();
    fs::write(dir.join("a-bound"), []).unwrap();
    until(|| dir.join("b-online").is_file());
    wait_binding_in(&b, client, addr, |e| e.is_none());
    fs::copy(&b, dir.join("B.before")).unwrap();

    let reply = exchange(6, 6, Some(7), &rebind_options(addr));
    assert_eq!(option(&reply, 2), Some(&B[..]));
    let granted = option(&reply, 3).is_some_and(|ia| option(&ia[12..], 5).is_some());
    assert_eq!(granted, accept);
    if granted {
        assert_eq!(address(&reply).0, addr);
    } else {
        assert_eq!(&option(&reply, 13).expect("Rebind status")[..2], &[0, 2]);
    }
    let first = wait_binding_in(&b, client, addr, |e| e.is_some() == granted);
    fs::copy(&b, dir.join("B.after-rebind")).unwrap();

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
    let log = dir.join(format!("{role}.log"));
    let id = duid
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":");
    // Seed only a distinct server identity, never a client binding or the other peer's file.
    fs::write(&path, format!("duid {id}\n")).unwrap();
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
    let mut proc = Process(cmd.stderr(fs::File::create(&log).unwrap()).spawn().unwrap());
    until(|| {
        assert!(
            proc.0.try_wait().unwrap().is_none(),
            "{}",
            fs::read_to_string(&log).unwrap()
        );
        listening(ns)
    });
    proc
}

fn run(dir: &Path, accept: bool) {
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
    let mut capture = start_udp_entry(
        &scope,
        547,
        &capture_dir,
        "dhcpv6",
        "rebind",
        &["--capture-seconds", "40"],
    );
    ready(&mut capture, &capture_dir);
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
            .env(
                "GW_DHCP6_CASE",
                if accept {
                    "handoff-accept"
                } else {
                    "handoff-decline"
                },
            )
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
    let mut b = broker(&net.0[2], dir, "B", &B, accept);
    fs::write(dir.join("b-online"), []).unwrap();
    assert!(wait(&mut worker, 15).success());
    assert_eq!(old_db, fs::read(dir.join("A.leases")).unwrap());
    signal(&capture, libc::SIGTERM);
    assert!(wait(&mut capture, 10).success());
    detached(&scope);
    let status = snapshot(&capture_dir);
    assert!(
        status.final_accounted && status.reconciles() && !status.incomplete && !status.has_loss()
    );
    assert_eq!(status.kernel.matched, 8);
    let bundle = export(&capture_dir);
    let expected: Vec<Packet> = serde_json::from_slice(&fs::read(oracle).unwrap()).unwrap();
    check_packets(&bundle, &expected);
    let wire: Vec<_> = bundle
        .facts
        .iter()
        .map(|f| match &f.kind {
            FactKind::PacketMeta(p) => p.payload_byte0.unwrap(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(wire, [1, 2, 3, 7, 6, 7, 5, 7]);
    let phases: Vec<_> = bundle
        .program_flows
        .iter()
        .flat_map(|f| &f.stages)
        .filter_map(|s| s.phase.as_deref())
        .collect();
    assert_eq!(
        phases,
        [
            "receive_reply",
            "send_rebind",
            "receive_reply",
            "receive_reply"
        ]
    );
    let ops: Vec<_> = bundle
        .protocol_ir
        .iter()
        .map(|i| i.operation.as_str())
        .collect();
    assert_eq!(ops, ["dhcpv6_rebind"]);
    let checks: Value =
        serde_json::from_slice(&fs::read(dir.join("server-checks.json")).unwrap()).unwrap();
    signal(&b, libc::SIGTERM);
    assert!(wait(&mut b, 5).success());
    drop(scope);
    assert!(!scope_path.exists());
    let names = net.0.clone();
    net.remove();
    assert!(
        names
            .iter()
            .all(|n| !Path::new("/run/netns").join(n).exists())
    );
    let result = json!({"b_authoritative":accept,"a_stopped_before_b_started":true,
        "wire":wire,"cli_phases":phases,"cli_operations":ops,"matched":status.kernel.matched,
        "loss_free":true,"server_checks":checks,"cleaned":true});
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
    for (case, accept) in [("adopt", true), ("decline", false)] {
        run(&out.join(case), accept);
    }
}
