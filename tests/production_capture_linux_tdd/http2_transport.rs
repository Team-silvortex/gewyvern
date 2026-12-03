use super::*;

fn in_private_netns(test: impl FnOnce() + Send + 'static) {
    thread::spawn(move || {
        // The short-lived thread owns this netns. Never configure the host's lo.
        // SAFETY: unshare has no pointer arguments; check success before running ip/tc.
        assert_eq!(
            unsafe { libc::unshare(libc::CLONE_NEWNET) },
            0,
            "{}",
            std::io::Error::last_os_error()
        );
        assert!(
            Command::new("ip")
                .args(["link", "set", "lo", "up"])
                .status()
                .unwrap()
                .success()
        );
        test();
    })
    .join()
    .unwrap();
}

fn tc(args: &[&str]) {
    assert!(
        Command::new("tc").args(args).status().unwrap().success(),
        "{args:?}"
    );
}

#[test]
#[ignore = "Linux root/BPF, netns, ip, tc netem, Node; GEWY_H2_SEQ_OUT=new-directory"]
fn duplicate_payload_is_not_frame_evidence() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_SEQ_OUT").unwrap());
    in_private_netns(move || {
        tc(&[
            "qdisc",
            "add",
            "dev",
            "lo",
            "root",
            "netem",
            "duplicate",
            "100%",
        ]);
        let (status, report, client) =
            http2::observe_exchange(&dir, false, "server-reset", "server", "client", 1);
        assert_eq!(
            client,
            json!({"reset":1,"reset_code":8,"ended":3,"goaway_last":3,"goaway_code":0})
        );
        assert_eq!(status.code(), Some(3), "{report}");
        assert_eq!(report["incomplete"], true);
        let row = &report["connections"][0];
        assert_eq!(row["outcome"], "sequence_discontinuity");
        assert_eq!(row["events"], json!([]));
        assert!(row.get("data_accounting").is_none());
        let fault = &row["sequence_context"];
        let len = fault["payload_octets"].as_i64().unwrap();
        assert!(len > 0);
        assert_eq!(fault["delta_from_expected"], -len);
        assert_eq!(fault["previous_close_flags"], 0);
        assert_eq!(fault["tcp_flags"].as_u64().unwrap() & 0x37, 0x10);
    });
}

fn marked_lane(delay: bool) {
    tc(&[
        "qdisc", "add", "dev", "lo", "root", "handle", "1:", "prio", "bands", "3", "priomap", "0",
        "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0",
    ]);
    tc(&[
        "qdisc",
        "add",
        "dev",
        "lo",
        "parent",
        "1:3",
        "handle",
        "30:",
        "netem",
        "delay",
        if delay { "80ms" } else { "0ms" },
    ]);
    tc(&[
        "filter", "add", "dev", "lo", "parent", "1:", "protocol", "ip", "pref", "1", "u32",
        "match", "ip", "tos", "0x28", "0xfc", "flowid", "1:3",
    ]);
}

fn check_lane(dir: &Path) {
    let q = Command::new("tc")
        .args(["-j", "-s", "qdisc", "show", "dev", "lo"])
        .output()
        .unwrap();
    assert!(q.status.success());
    let stats: Vec<Value> = serde_json::from_slice(&q.stdout).unwrap();
    let lane = stats.iter().find(|s| s["handle"] == "30:").unwrap();
    assert!(lane["packets"].as_u64().unwrap() >= 1);
    assert_eq!(lane["drops"], 0);
    fs::write(dir.join("qdisc.json"), &q.stdout).unwrap();
}

fn server_oracle(dir: &Path) -> Value {
    serde_json::from_str(
        fs::read_to_string(dir.join("port"))
            .unwrap()
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap()
}

#[test]
#[ignore = "Linux root/BPF, netns, ip, tc netem, python3-h2; GEWY_H2_GAP_OUT=new-directory"]
fn late_first_segment_withholds_only_server_frames() {
    let root = PathBuf::from(std::env::var_os("GEWY_H2_GAP_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    for delay in [false, true] {
        let dir = root.join(if delay { "delayed" } else { "control" });
        in_private_netns(move || {
            marked_lane(delay);
            let (status, report, client) =
                http2::observe_exchange(&dir, true, "stream-flow", "gap-server", "gap-client", 1);
            check_lane(&dir);
            let server = server_oracle(&dir);
            assert_eq!(server, json!({"upload":[13],"data_wire_octets":[25,21]}));
            assert_eq!(
                client,
                json!({"data":[[16,false],[12,true]],"ended":[1],"post_end_ping_ack":true})
            );
            assert_eq!(status.code(), Some(if delay { 3 } else { 0 }), "{report}");
            assert_eq!(report["kind"], "http2_stream_flow");
            assert_eq!(report["incomplete"], delay);
            check_directions(&report["connections"][0], &server, &client, delay);
        });
    }
}

fn initial() -> Value {
    json!({"type":"settings_initial_window_size","initial_window_octets":65535,"delta_octets":0})
}

fn data(n: u64, end: bool) -> Value {
    json!({"type":"data","stream_id":1,"flow_controlled_octets":n,"data_octets":n,"end_stream":end})
}

fn totals(frames: usize, bytes: u64) -> Value {
    json!({"frames":frames,"flow_controlled_octets":bytes.to_string(),"data_octets":bytes.to_string(),"padding_overhead_octets":"0"})
}

fn check_request(row: &Value, server: &Value) {
    let cl = &row["client"];
    assert_eq!(cl["outcome"], "framed");
    let sent = server["upload"][0].as_u64().unwrap();
    assert_eq!(cl["events"], json!([initial(), data(sent, true)]));
    assert_eq!(cl["data_accounting"], totals(1, sent));
    assert!(cl.get("sequence_context").is_none());
}

fn check_directions(row: &Value, server: &Value, client: &Value, delay: bool) {
    check_request(row, server);
    let sv = &row["server"];
    if delay {
        assert_eq!(sv["outcome"], "sequence_discontinuity", "{row}");
        assert_eq!(sv["events"], json!([]));
        assert!(sv.get("data_accounting").is_none());
        let fault = &sv["sequence_context"];
        assert_eq!(fault["delta_from_expected"], server["data_wire_octets"][0]);
        assert_eq!(fault["payload_octets"], server["data_wire_octets"][1]);
        assert_eq!(fault["previous_close_flags"], 0);
        assert_eq!(fault["tcp_flags"].as_u64().unwrap() & 0x37, 0x10);
    } else {
        assert_eq!(sv["outcome"], "framed");
        let received = client["data"].as_array().unwrap();
        let mut expected = vec![initial()];
        let mut sum = 0;
        for frame in received {
            let n = frame[0].as_u64().unwrap();
            expected.push(data(n, frame[1].as_bool().unwrap()));
            sum += n;
        }
        assert_eq!(sv["events"], json!(expected));
        assert_eq!(sv["data_accounting"], totals(received.len(), sum));
        assert!(sv.get("sequence_context").is_none());
    }
}

#[test]
#[ignore = "Linux root/BPF, netns, ip, tc netem, python3-h2; GEWY_H2_PAIR_OUT=new-directory"]
fn gap_on_one_socket_keeps_the_other_socket_framed() {
    qualify_pair("GEWY_H2_PAIR_OUT", false);
}

#[test]
#[ignore = "Linux root/BPF, netns, ip, tc netem, python3-h2; GEWY_H2_TUPLE_OUT=new-directory"]
fn reused_tuple_does_not_merge_socket_lifetimes() {
    qualify_pair("GEWY_H2_TUPLE_OUT", true);
}

fn qualify_pair(output: &str, reuse: bool) {
    let root = PathBuf::from(std::env::var_os(output).unwrap());
    fs::create_dir(&root).unwrap();
    let server_role = if reuse {
        "reuse-pair-server"
    } else {
        "gap-pair-server"
    };
    for (case, role, paths) in [
        (
            "first",
            if reuse {
                "first-reuse-pair-client"
            } else {
                "first-pair-client"
            },
            ["/gap", "/healthy"],
        ),
        (
            "last",
            if reuse {
                "last-reuse-pair-client"
            } else {
                "last-pair-client"
            },
            ["/healthy", "/gap"],
        ),
    ] {
        let dir = root.join(case);
        in_private_netns(move || {
            marked_lane(true);
            let (status, report, clients) =
                http2::observe_exchange(&dir, true, "stream-flow", server_role, role, 2);
            check_lane(&dir);
            assert_eq!(status.code(), Some(3), "{report}");
            assert_eq!(report["incomplete"], true);
            assert_eq!(report["kind"], "http2_stream_flow");
            let senders = server_oracle(&dir);
            let senders = senders.as_array().unwrap();
            let clients = clients.as_array().unwrap();
            assert_eq!((senders.len(), clients.len()), (2, 2));
            assert_ne!(clients[0]["cookie"], clients[1]["cookie"]);
            assert_eq!(
                clients[0]["client_endpoint"] == clients[1]["client_endpoint"],
                reuse
            );
            for (client, path) in clients.iter().zip(paths) {
                let delay = path == "/gap";
                assert_eq!(client["path"], path);
                assert_eq!(client["ended"], json!([1]));
                assert_eq!(client["post_end_ping_ack"], true);
                assert_eq!(
                    client["data"],
                    if delay {
                        json!([[16, false], [12, true]])
                    } else {
                        json!([[19, false], [15, true]])
                    }
                );
                let server = senders.iter().find(|v| v["path"] == path).unwrap();
                assert_eq!(
                    server["upload"],
                    if delay { json!([13]) } else { json!([16]) }
                );
                assert_eq!(
                    server["data_wire_octets"],
                    if delay {
                        json!([25, 21])
                    } else {
                        json!([28, 24])
                    }
                );
                let row = socket_row(&report, client, server);
                check_directions(row, server, client, delay);
            }
        });
    }
}

fn socket_row<'a>(report: &'a Value, client: &Value, server: &Value) -> &'a Value {
    assert_eq!(client["client_endpoint"][0], "127.0.0.1");
    assert_eq!(server["client_endpoint"], client["client_endpoint"]);
    assert_eq!(server["server_endpoint"], client["server_endpoint"]);
    assert_eq!(
        client["server_endpoint"],
        json!(["127.0.0.1", report["remote_tcp_port"]])
    );
    let row = report["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["socket_cookie"] == client["cookie"])
        .unwrap();
    assert_eq!(row["local_port"], client["client_endpoint"][1]);
    row
}

#[test]
#[ignore = "Linux root/BPF, netns, ip, python3-h2; GEWY_H2_ABORT_OUT=new-directory"]
fn abortive_close_does_not_end_stream_or_poison_reconnected_socket() {
    let root = PathBuf::from(std::env::var_os("GEWY_H2_ABORT_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    for (case, role, partial) in [
        ("between", "between-abort-pair-client", false),
        ("partial", "partial-abort-pair-client", true),
    ] {
        let dir = root.join(case);
        in_private_netns(move || {
            let (status, report, clients) =
                http2::observe_exchange(&dir, true, "stream-flow", "abort-pair-server", role, 2);
            assert_eq!(report["kind"], "http2_stream_flow");
            assert_eq!(report["incomplete"], partial, "{report}");
            assert_eq!(status.code(), Some(if partial { 3 } else { 0 }), "{report}");
            let servers = server_oracle(&dir);
            let [old, new] = clients.as_array().unwrap().as_slice() else {
                panic!("expected two client sockets")
            };
            let [first, second] = servers.as_array().unwrap().as_slice() else {
                panic!("expected two accepted sockets")
            };
            assert_ne!(old["cookie"], new["cookie"]);
            assert_eq!(old["client_endpoint"], new["client_endpoint"]);
            assert_eq!(old["path"], format!("/{case}"));
            assert_eq!(old["path"], first["path"]);
            assert_eq!(old["data"], json!([[16, false]]));
            assert_eq!(old["ended"], json!([]));
            assert_eq!(old["transport"], "ECONNRESET");
            assert_eq!(old["final_wire_prefix"], if partial { 12 } else { 0 });
            assert_eq!(old["final_wire_prefix"], first["final_wire_prefix"]);
            assert_eq!(first["upload"], json!([13]));
            let row = socket_row(&report, old, first);
            if partial {
                check_request(row, first);
                assert_eq!(row["server"]["outcome"], "partial_frame");
                assert_eq!(row["server"]["events"], json!([]));
                assert!(row["server"].get("data_accounting").is_none());
                assert!(row["server"].get("sequence_context").is_none());
            } else {
                check_directions(row, first, old, false);
            }
            assert_eq!(new["path"], "/healthy");
            assert_eq!(second["path"], new["path"]);
            assert_eq!(new["data"], json!([[19, false], [15, true]]));
            assert_eq!(new["ended"], json!([1]));
            assert_eq!(new["post_end_ping_ack"], true);
            assert_eq!(second["upload"], json!([16]));
            check_directions(socket_row(&report, new, second), second, new, false);
        });
    }
}
