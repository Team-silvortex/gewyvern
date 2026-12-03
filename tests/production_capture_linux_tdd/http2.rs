use super::http_status::{start_observer, start_observer_with, until};
use super::*;
#[path = "http2_client_wire.rs"]
mod client_wire;
#[path = "http2_halfclose.rs"]
mod halfclose;
#[path = "http2_initial_window.rs"]
mod initial_window;
#[path = "http2_multistream.rs"]
mod multistream;
#[path = "http2_padding_wire.rs"]
mod padding_wire;
#[path = "http2_priority_wire.rs"]
mod priority_wire;
#[path = "http2_push.rs"]
mod push;
#[path = "http2_push_settings.rs"]
mod push_settings;
#[path = "http2_window.rs"]
mod window;

type WireCase = (Vec<u8>, &'static str, Value, Value);

fn peer(role: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/setpriv");
    cmd.env_clear().current_dir("/tmp").args([
        "--reuid=65534",
        "--regid=65534",
        "--clear-groups",
        "--no-new-privs",
    ]);
    macro_rules! flow_peer {
        ($($file:literal),+) => {
            concat!(
                $(include_str!($file), "\n",)+
                include_str!("http2_flow_peer_main.py")
            )
        };
    }
    let script = match role {
        "window-server" | "window-client" => Some(include_str!("http2_window_peer.py")),
        "multi-server" | "multi-client" => Some(flow_peer!("http2_multistream_peer.py")),
        "conn-server" | "conn-client" => Some(flow_peer!("http2_connection_peer.py")),
        "initial-server" | "initial-client" => Some(flow_peer!("http2_initial_window_peer.py")),
        "regrow-server" | "regrow-client" => Some(flow_peer!("http2_regrow_peer.py")),
        "halfclose-server" | "halfclose-client" => Some(flow_peer!("http2_halfclose_peer.py")),
        "empty-end-server" | "empty-end-client" => Some(flow_peer!("http2_empty_end_peer.py")),
        "pad-credit-server" | "pad-credit-client" => Some(flow_peer!("http2_pad_credit_peer.py")),
        "pad-conn-server" | "pad-conn-client" => Some(flow_peer!("http2_pad_conn_peer.py")),
        "gap-server" | "gap-client" => Some(flow_peer!("http2_gap_peer.py")),
        "abort-pair-server" | "between-abort-pair-client" | "partial-abort-pair-client" => {
            cmd.env("GEWY_TEST_SO_COOKIE", libc::SO_COOKIE.to_string());
            Some(flow_peer!(
                "http2_gap_peer.py",
                "http2_gap_pair.py",
                "http2_abort_peer.py"
            ))
        }
        "gap-pair-server"
        | "first-pair-client"
        | "last-pair-client"
        | "reuse-pair-server"
        | "first-reuse-pair-client"
        | "last-reuse-pair-client" => {
            cmd.env("GEWY_TEST_SO_COOKIE", libc::SO_COOKIE.to_string());
            Some(flow_peer!("http2_gap_peer.py", "http2_gap_pair.py"))
        }
        "request-end-server" | "request-end-client" => {
            Some(flow_peer!("http2_request_end_peer.py"))
        }
        _ => None,
    };
    if let Some(script) = script {
        cmd.args(["/usr/bin/python3", "-I", "-c", script, role]);
    } else if matches!(role, "priority-client" | "push-client") {
        cmd.args([
            "/usr/bin/python3",
            "-I",
            "-c",
            if role == "push-client" {
                include_str!("http2_push_peer.py")
            } else {
                include_str!("http2_priority_peer.py")
            },
        ]);
    } else if role == "push-server" {
        cmd.args(["/usr/bin/node", "-e", include_str!("http2_push_server.cjs")]);
    } else {
        cmd.args(["/usr/bin/node", "-e", include_str!("http2_peer.cjs"), role]);
    }
    cmd
}

fn release_client(scope: &Scope, client: &mut Process) {
    fs::write(scope.0.join("cgroup.procs"), client.0.id().to_string()).unwrap();
    client.0.stdin.take().unwrap().write_all(b"go\n").unwrap();
}

#[test]
#[ignore = "Linux root/BPF and Node http2; GEWY_H2_OUT=new-directory"]
fn production_cli_http2() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_OUT").unwrap());
    multiplex(dir, false, "server-reset");
}

#[test]
#[ignore = "Linux root/BPF, Node and python3-h2; GEWY_H2_PRIORITY_OUT=new-directory"]
fn priority_request_interop() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_PRIORITY_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    for scenario in ["priority", "priority-combined"] {
        multiplex(dir.join(scenario), true, scenario);
    }
}

#[test]
#[ignore = "Linux root/BPF and Node http2; GEWY_H2_DUPLEX_OUT=new-directory"]
fn reset_direction_on_multiplexed_socket() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_DUPLEX_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    multiplex(dir.join("server-reset"), true, "server-reset");
    multiplex(dir.join("client-reset"), true, "client-reset");
    multiplex(dir.join("continued-headers"), true, "continued-headers");
    multiplex(dir.join("padded"), true, "padded");
    client_wire::check(&dir.join("client-wire"));
}

fn exchange(
    dir: &Path,
    duplex: bool,
    scenario: &str,
    server_role: &str,
    client_role: &str,
) -> (Value, Value) {
    let (status, report, client) =
        observe_exchange(dir, duplex, scenario, server_role, client_role, 1);
    assert_eq!(status.code(), Some(0), "HTTP/2 capture: {report}");
    assert_eq!(report["incomplete"], false);
    (report, client)
}

pub(super) fn observe_exchange(
    dir: &Path,
    duplex: bool,
    scenario: &str,
    server_role: &str,
    client_role: &str,
    expected_connections: usize,
) -> (std::process::ExitStatus, Value, Value) {
    fs::create_dir(dir).unwrap();
    let scope = Scope(
        format!(
            "/sys/fs/cgroup/gewyvern-production-test-h2-{duplex}-{}",
            std::process::id()
        )
        .into(),
    );
    fs::create_dir(&scope.0).unwrap();
    let port_file = dir.join("port");
    let mut server = Process(
        peer(server_role)
            .arg(scenario)
            .stdout(fs::File::create(&port_file).unwrap())
            .spawn()
            .unwrap(),
    );
    let mut port = None;
    until(|| {
        assert!(server.0.try_wait().unwrap().is_none());
        port = fs::read_to_string(&port_file)
            .unwrap()
            .trim()
            .parse::<u16>()
            .ok();
        port.is_some()
    });
    let port = port.unwrap();
    let mut capture = start_observer_with(
        "capture-http2",
        dir,
        &scope,
        port,
        if scenario == "stream-flow" {
            &["--stream-flow"]
        } else if scenario == "push-settings" {
            &["--push-settings"]
        } else if duplex {
            &["--client-resets"]
        } else {
            &[]
        },
    );
    let oracle = dir.join("client.json");
    let mut client = Process(
        peer(client_role)
            .arg(port.to_string())
            .arg(scenario)
            .stdin(Stdio::piped())
            .stdout(fs::File::create(&oracle).unwrap())
            .spawn()
            .unwrap(),
    );
    release_client(&scope, &mut client);
    assert!(wait(&mut client, 20).success());
    if matches!(
        server_role,
        "server"
            | "window-server"
            | "multi-server"
            | "conn-server"
            | "initial-server"
            | "regrow-server"
            | "halfclose-server"
            | "request-end-server"
            | "empty-end-server"
            | "pad-credit-server"
            | "pad-conn-server"
            | "gap-server"
            | "gap-pair-server"
            | "reuse-pair-server"
            | "abort-pair-server"
    ) {
        assert!(
            wait(&mut server, 5).success(),
            "server oracle did not close cleanly"
        );
    }
    signal(&capture, libc::SIGTERM);
    let status = wait(&mut capture, 10);
    detached(&scope);
    let client: Value = serde_json::from_slice(&fs::read(oracle).unwrap()).unwrap();
    let raw = fs::read_to_string(dir.join("report.json")).unwrap();
    assert!(!raw.contains("private-h2-"));
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert!(
        report["counters"]
            .as_object()
            .unwrap()
            .values()
            .all(|v| v == 0)
    );
    let rows = report["connections"].as_array().unwrap();
    assert_eq!(rows.len(), expected_connections, "{report}");
    (status, report, client)
}

fn multiplex(dir: PathBuf, duplex: bool, scenario: &str) {
    let priority = matches!(scenario, "priority" | "priority-combined");
    let client_reset = scenario == "client-reset";
    let continued = scenario == "continued-headers";
    let (report, client) = exchange(
        &dir,
        duplex,
        scenario,
        "server",
        if priority {
            "priority-client"
        } else {
            "client"
        },
    );
    let rows = report["connections"].as_array().unwrap();
    let reset =
        json!({"type":"rst_stream","stream_id":client["reset"],"error_code":client["reset_code"]});
    let end = json!({"type":"end_stream","frame":if continued {"headers"} else {"data"},"stream_id":client["ended"]});
    let goaway = json!({"type":"goaway","last_stream_id":client["goaway_last"],"error_code":client["goaway_code"]});
    let server = if duplex {
        assert_eq!(report["scope"], "ipv4_loopback_client_bidirectional");
        assert_eq!(rows[0]["client"]["outcome"], "framed");
        if priority {
            assert_eq!(
                client["priority_request"],
                json!({"stream_id":3,"parent":1,"weight":256,"exclusive":true})
            );
            assert_eq!(rows[0]["client"]["priority_headers"], 1);
            assert!(rows[0]["server"].get("priority_headers").is_none());
            if scenario == "priority-combined" {
                assert_eq!(rows[0]["client"]["continued_header_blocks"], 1);
                assert_eq!(
                    rows[0]["client"]["padded_frames"],
                    json!({"headers":1,"data":0})
                );
            } else {
                assert!(rows[0]["client"].get("continued_header_blocks").is_none());
                assert!(rows[0]["client"].get("padded_frames").is_none());
            }
        }
        if continued {
            assert_eq!(
                client["verified_response"],
                json!({"status":204,"field_bytes":24017})
            );
            assert_eq!(rows[0]["client"]["continued_header_blocks"], 1);
            assert_eq!(rows[0]["server"]["continued_header_blocks"], 1);
        }
        if scenario == "padded" {
            assert_eq!(client["verified_response"]["status"], 200);
            assert_eq!(client["upload_bytes"], 19);
            assert_eq!(client["response_bytes"], 17);
            for direction in ["client", "server"] {
                for kind in ["headers", "data"] {
                    assert!(
                        rows[0][direction]["padded_frames"][kind]
                            .as_u64()
                            .is_some_and(|n| n > 0),
                        "no observed padded {direction} {kind}: {}",
                        rows[0]
                    );
                }
            }
        }
        assert_eq!(
            rows[0]["client"]["events"],
            if client_reset {
                json!([reset])
            } else {
                json!([])
            }
        );
        &rows[0]["server"]
    } else {
        assert_eq!(report["scope"], "ipv4_loopback_client_ingress");
        &rows[0]
    };
    assert_eq!(server["outcome"], "framed");
    let events = server["events"].as_array().unwrap();
    if client_reset {
        assert!(
            events.len() >= 2 && events[0] == end && events[1..].iter().all(|v| *v == goaway),
            "{events:?}"
        );
        return;
    }
    // Both stream outcomes must precede the GOAWAY triggered by the client ping.
    assert!(events.len() >= 3, "{events:?}");
    assert!(
        events[..2].contains(&reset) && events[..2].contains(&end),
        "{events:?}"
    );
    assert!(events[2..].iter().all(|v| *v == goaway), "{events:?}");
}

#[test]
#[ignore = "Linux root/BPF and Node; GEWY_H2_BOUNDARY_OUT=new-directory"]
fn controlled_frame_boundaries() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_BOUNDARY_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    let scope = Scope(
        format!(
            "/sys/fs/cgroup/gewyvern-production-test-h2-wire-{}",
            std::process::id()
        )
        .into(),
    );
    fs::create_dir(&scope.0).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut capture = start_observer("capture-http2", &dir, &scope, port);
    let settings = [0, 0, 0, 4, 0, 0, 0, 0, 0];
    let headers_end = [0, 0, 1, 1, 5, 0, 0, 0, 1, 0x88];
    let goaway = [
        0, 0, 10, 7, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0x41, 0x42,
    ];
    let complete = [&settings[..], &headers_end, &goaway].concat();
    let trunc = &complete[..complete.len() - 1];
    let open = [0, 0, 1, 1, 1, 0, 0, 0, 3, 0x88];
    let middle = [0, 0, 3, 9, 0, 0, 0, 0, 3, 0, 1, b'x'];
    let final_part = [0, 0, 2, 9, 4, 0, 0, 0, 3, 1, b'y'];
    let mut go_three = goaway;
    go_three[12] = 3;
    let split = [&settings[..], &open, &middle, &final_part, &go_three].concat();
    let mut no_end = open;
    no_end[4] = 0;
    let mut ignored_flag = final_part;
    ignored_flag[4] |= 1; // Undefined for CONTINUATION; must not imply END_STREAM.
    let data_end = [0, 0, 0, 0, 1, 0, 0, 0, 3];
    let data_after = [&settings[..], &no_end, &middle, &ignored_flag, &data_end].concat();
    let pending = [&settings[..], &headers_end, &open].concat();
    let partial_tail = [&pending[..], &middle, &final_part[..10]].concat();
    let orphan = [&settings[..], &final_part].concat();
    let mut other = final_part;
    other[8] = 5;
    let wrong_stream = [&pending[..], &other].concat();
    let interleaved = [&pending[..], &goaway].concat();
    let push = [0, 0, 5, 5, 4, 0, 0, 0, 1, 0, 0, 0, 2, 0x82];
    let promise = [&settings[..], &push].concat();
    let mut over_limit = settings.to_vec();
    for i in 0..25 {
        let mut end = headers_end;
        end[8] = 2 * i + 1;
        over_limit.extend(end);
    }
    let go = json!({"type":"goaway","last_stream_id":1,"error_code":0});
    let cases = [
        (
            &complete[..],
            "framed",
            json!([{"type":"end_stream","frame":"headers","stream_id":1},go]),
            0,
        ),
        (
            &split,
            "framed",
            json!([{"type":"end_stream","frame":"headers","stream_id":3},
            {"type":"goaway","last_stream_id":3,"error_code":0}]),
            1,
        ),
        (
            &data_after,
            "framed",
            json!([{"type":"end_stream","frame":"data","stream_id":3}]),
            1,
        ),
        (trunc, "partial_frame", json!([]), 0),
        (&pending, "partial_frame", json!([]), 0),
        (&partial_tail, "partial_frame", json!([]), 0),
        (&orphan, "malformed_frame", json!([]), 0),
        (&wrong_stream, "malformed_frame", json!([]), 0),
        (&interleaved, "malformed_frame", json!([]), 0),
        (
            &promise,
            "framed",
            json!([{"type":"push_promise","parent_stream_id":1,"promised_stream_id":2}]),
            0,
        ),
        (&over_limit, "limit_reached", json!([]), 0),
    ];
    let mut cases: Vec<WireCase> = cases
        .into_iter()
        .map(|(bytes, outcome, events, blocks)| {
            (
                bytes.to_vec(),
                outcome,
                events,
                if blocks == 0 {
                    json!({})
                } else {
                    json!({"continued_header_blocks":blocks})
                },
            )
        })
        .collect();
    cases.extend(padding_wire::cases());
    cases.extend(priority_wire::cases());
    cases.extend(push::cases());
    cases.extend(window::cases());
    let mut client = Process(
        peer("wire")
            .args([port.to_string(), cases.len().to_string()])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    release_client(&scope, &mut client);
    let mut ports = Vec::new();
    for (bytes, outcome, _, _) in &cases {
        let mut accepted = None;
        until(|| {
            accepted = listener.accept().ok();
            accepted.is_some()
        });
        let (mut s, peer) = accepted.unwrap();
        ports.push(peer.port());
        s.set_nodelay(true).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        // Delivery acknowledgements force separate kernel observations, not just separate writes.
        for chunk in bytes.chunks(if *outcome == "framed" { 1 } else { bytes.len() }) {
            s.write_all(chunk).unwrap();
            let mut echoed = vec![0; chunk.len()];
            s.read_exact(&mut echoed).unwrap();
            assert_eq!(echoed, chunk);
        }
    }
    assert!(wait(&mut client, 10).success());
    signal(&capture, libc::SIGTERM);
    assert_eq!(wait(&mut capture, 10).code(), Some(3));
    detached(&scope);
    let r: Value = serde_json::from_slice(&fs::read(dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(r["incomplete"], true);
    let rows = r["connections"].as_array().unwrap();
    assert_eq!(rows.len(), cases.len());
    for ((bytes, outcome, events, metadata), port) in cases.iter().zip(ports) {
        let row = rows.iter().find(|r| r["local_port"] == port).unwrap();
        assert_eq!(row["outcome"], *outcome);
        assert_eq!(&row["events"], events);
        for field in [
            "padded_frames",
            "continued_header_blocks",
            "priority_headers",
            "window_updates",
        ] {
            assert_eq!(row.get(field), metadata.get(field), "{field} in {row}");
        }
        if *outcome != "framed" || metadata.get("data_accounting").is_some() {
            assert_eq!(row.get("data_accounting"), metadata.get("data_accounting"));
        }
        if *outcome == "framed" {
            assert_eq!(row["server_payload_segments"], bytes.len());
        }
    }
}
