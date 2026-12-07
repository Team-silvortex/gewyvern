//! Renew on the original client socket while both peers hold the same IA.
use super::*;

pub(super) fn renew(
    dir: &Path,
    client: &[u8],
    addr: [u8; 16],
    original: [u64; 2],
    case: Case,
    exchange: &mut impl FnMut(u8, u8, Option<u8>, &[u8]) -> Vec<u8>,
) {
    fs::write(dir.join("b-adopted"), []).unwrap();
    until(|| dir.join("both-online").is_file());
    let labels = ["A", "B"];
    let select = usize::from(case == Case::ReturnSelectB);
    let binding = |i: usize| dir.join(format!("{}.leases", labels[i]));
    let before = [0, 1].map(|i| {
        let expiry = wait_binding_in(&binding(i), client, addr, |e| e.is_some()).unwrap();
        fs::copy(binding(i), dir.join(format!("{}.before-renew", labels[i]))).unwrap();
        expiry
    });
    assert_eq!(
        before, original,
        "restart must preserve both pre-existing expiries"
    );
    thread::sleep(Duration::from_millis(1200));
    let target = [A, B][select];
    let reply = exchange(5, 5, Some(7), &binding_options(&target, addr));
    let sender = option(&reply, 2).unwrap();
    assert_eq!(sender, target);
    assert_eq!(address(&reply).0, addr);
    let source = fs::read_to_string(dir.join("renew-source")).unwrap();
    assert_eq!(source, labels[select]);
    let after = [0, 1].map(|i| {
        let expiry = wait_binding_in(&binding(i), client, addr, |e| {
            if i == select {
                e.is_some_and(|v| v > before[i])
            } else {
                e.is_some()
            }
        })
        .unwrap();
        fs::copy(binding(i), dir.join(format!("{}.after-renew", labels[i]))).unwrap();
        expiry
    });
    let other = 1 - select;
    assert_eq!(
        before[other], after[other],
        "the unselected binding changed"
    );
    let checks = json!({
        "granted_by":"A", "adopted_by":"B", "a_reopened_original_binding": true,
        "selected_server":labels[select],"reply_source_peer":source,"reply_duid_peer":if sender == A {"A"} else {"B"},
        "same_client_iaid_address":true, "matching_xid":true, "extra_datagrams_in_600ms":0,
        "a_expiry_delta_seconds":after[0]-before[0], "b_expiry_delta_seconds":after[1]-before[1],
        "a_stale_by_seconds_before_renew":before[1]-before[0]
    });
    fs::write(
        dir.join("server-checks.json"),
        serde_json::to_vec_pretty(&checks).unwrap(),
    )
    .unwrap();
}

fn udp6(ns: &str) -> [u64; 2] {
    let out = Command::new("ip")
        .args(["netns", "exec", ns, "cat", "/proc/net/snmp6"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let table = std::str::from_utf8(&out.stdout).unwrap();
    ["Udp6InDatagrams", "Udp6OutDatagrams"].map(|key| {
        table
            .lines()
            .find_map(|l| {
                let mut cols = l.split_whitespace();
                (cols.next() == Some(key)).then(|| cols.next().unwrap().parse::<u64>().unwrap())
            })
            .expect("namespace UDPv6 counter")
    })
}

pub(super) fn restart_and_measure(
    dir: &Path,
    net: &Network,
    original_db: &[u8],
    worker: &mut Process,
    b: &mut Process,
    case: Case,
    run_exchange: impl FnOnce(),
) -> Value {
    until(|| {
        assert!(worker.0.try_wait().unwrap().is_none());
        dir.join("b-adopted").is_file()
    });
    let path = dir.join("A.leases");
    assert_eq!(fs::read(&path).unwrap(), original_db);
    fs::copy(&path, dir.join("A.stopped")).unwrap();
    let a_ns = &net.0[1];
    let b_ns = &net.0[2];
    let mut a = launch_broker(a_ns, &path, &dir.join("A.return.log"), false);
    assert!(listening(a_ns) && listening(b_ns));
    let before = [a_ns, b_ns].map(|ns| udp6(ns));
    run_exchange();
    assert!(wait(worker, 15).success());
    assert!(a.0.try_wait().unwrap().is_none() && b.0.try_wait().unwrap().is_none());
    let after = [a_ns, b_ns].map(|ns| udp6(ns));
    let deltas = [0, 1].map(|i| [0, 1].map(|j| after[i][j].checked_sub(before[i][j]).unwrap()));
    let expected = match case {
        Case::BothThenRenew(Peer::A) => [[2, 2], [2, 1]],
        Case::BothThenRenew(Peer::B) | Case::HeldRenew(Held::Once) => [[2, 1], [2, 2]],
        Case::HeldRenew(Held::Retry) => [[3, 1], [3, 3]],
        Case::HeldRenew(Held::NextRenew(_)) => [[4, 1], [4, 4]],
        Case::HeldRenew(Held::Sockets(_)) => [[2, 0], [2, 2]],
        _ => [
            [1, u64::from(case != Case::ReturnSelectB)],
            [1, u64::from(case != Case::ReturnSelectA)],
        ],
    };
    assert_eq!(
        deltas, expected,
        "unexpected server UDPv6 receive/send deltas for the measured window"
    );
    signal(&a, libc::SIGTERM);
    assert!(wait(&mut a, 5).success());
    json!({"A":{"received":deltas[0][0],"sent":deltas[0][1]}, "B":{"received":deltas[1][0],"sent":deltas[1][1]}})
}

#[test]
#[ignore = "Linux root/BPF, bridge, DHCPv6 dnsmasq; GEWY_DHCP6_RETURN_OUT=fresh directory"]
fn production_cli_dhcpv6_stale_return() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_RETURN_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    for (name, case) in [
        ("select-b", Case::ReturnSelectB),
        ("select-a-control", Case::ReturnSelectA),
    ] {
        run(&out.join(name), case);
    }
}
