use super::*;
use gewyvern::evidence::grpc::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!("../../docs/fixtures/", $name, "-synthetic.json"))
    };
}
const STATUS: &str = sample!("grpc-evidence-status");

fn invoke(sandbox: &Sandbox, json: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "grpc", "--report"])
        .arg(sandbox.path("private-report"));
    if json {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn guide_example_reports_the_same_status_at_the_same_position() {
    let raw = include_str!("../../docs/grpc-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let sandbox = Sandbox::new("grpc-guide");
    fs::write(sandbox.path("private-report"), raw).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &doc["exchange_summary"];
    assert_eq!(s["http_200_rpc_error_indexes"], json!([0]));
    assert_eq!(s["requests"][0]["grpc_status"], 7);
    assert_eq!(s["requests"][0]["status_source"], "trailers_only");
    assert_eq!(s["requests"][0]["status_at"], 2);
    assert_eq!(s["client"]["empty"], 1);
    assert_eq!(
        doc["transport"]["observations"][0]["events"][2]["request_index"],
        0
    );
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn options_and_help_run_before_startup() {
    evidence_cli::assert_report_options("grpc");
}

#[test]
fn synthetic_reports_agree_with_the_library_in_json_and_text_without_startup_or_mutation() {
    let sandbox = Sandbox::new("grpc-reports");
    let path = sandbox.path("private-report");
    fs::write(sandbox.path("broken"), "[broken private").unwrap();
    for (raw, code, phrase) in [
        (STATUS, 0, "HTTP 200 with nonzero grpc-status: 2"),
        (
            sample!("grpc-evidence-streaming"),
            0,
            "client/server messages 2/3",
        ),
        (
            sample!("grpc-evidence-resets"),
            0,
            "client RST_STREAM code 8",
        ),
        (
            sample!("grpc-evidence-unresolved"),
            3,
            "Unlinked connections[0].events[4]: server stream 1 (after reset)",
        ),
        (
            sample!("grpc-evidence-partial"),
            3,
            "2/4294967295 body octets",
        ),
        (sample!("http2-evidence-server"), 3, "Transport only"),
        (sample!("http2-evidence-resets"), 3, "Transport only"),
        (sample!("http2-evidence-push"), 3, "Transport only"),
        (sample!("http2-evidence-flow"), 3, "Transport only"),
        (sample!("http2-evidence-ordered"), 3, "no RPC observations"),
        (
            sample!("http2-evidence-connection"),
            3,
            "no RPC observations",
        ),
        (sample!("http2-evidence-unresolved"), 3, "gaps"),
        (sample!("http2-evidence-gaps"), 3, "gaps"),
        (
            r#"{"kind":"grpc_exchange_trace","schema_version":1,"connections":[]}"#,
            3,
            "no RPC observations",
        ),
    ] {
        fs::write(&path, raw).unwrap();
        for machine in [true, false] {
            let out = invoke(&sandbox, machine);
            assert_eq!(out.status.code(), Some(code), "{phrase}: {out:?}");
            assert!(out.stderr.is_empty());
            let text = String::from_utf8(out.stdout).unwrap();
            for hidden in [
                "private",
                "82006",
                "45222",
                "socket_cookie",
                "local_port",
                "/sys/fs/",
            ] {
                assert!(!text.contains(hidden), "{hidden}");
            }
            if machine {
                let result: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(result["kind"], "grpc_evidence");
                assert_eq!(result["schema_version"], 1);
                assert_eq!(result, json!(diagnose(raw).unwrap()));
            } else {
                assert!(text.contains(phrase), "{phrase}: {text}");
                if raw == STATUS {
                    assert!(text.contains("HTTP 200, grpc-status 13 INTERNAL"));
                    assert!(text.contains("grpc-status 14 UNAVAILABLE (trailers-only"));
                }
            }
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

fn begin(id: usize) -> Vec<Value> {
    vec![
        json!({"from":"client","frame":{"type":"request_headers","stream_id":id,"end_stream":true},"grpc_request":true}),
        json!({"from":"server","frame":{"type":"response_headers","stream_id":id,"status":200,"end_stream":false}}),
        json!({"from":"server","frame":{"type":"data","stream_id":id,"end_stream":false,"data_octets":3,"flow_controlled_octets":3},"message_headers":[]}),
    ]
}

#[test]
fn all_two_stream_finish_orders_keep_message_status_and_reset_on_the_original_request() {
    let sandbox = Sandbox::new("grpc-matrix");
    let mut rows = Vec::new();
    let mut expected = Vec::new();
    for order in [
        [0, 1, 2, 3],
        [0, 2, 1, 3],
        [0, 2, 3, 1],
        [2, 0, 1, 3],
        [2, 0, 3, 1],
        [2, 3, 0, 1],
    ] {
        for left in [Some(0), Some(13), None] {
            for right in [Some(0), Some(14), None] {
                let codes = [left, right];
                let mut events = begin(1);
                events.extend(begin(3));
                for which in order {
                    let n = which / 2;
                    let id = 2 * n + 1;
                    let event = if which % 2 == 0 {
                        json!({"from":"server","frame":{"type":"data","stream_id":id,"end_stream":false,
                            "data_octets":id+2,"flow_controlled_octets":id+3},
                            "message_headers":[{"message_octets":id,"compressed":false}]})
                    } else if let Some(code) = codes[n] {
                        json!({"from":"server","frame":{"type":"trailers","stream_id":id},"grpc_status":code})
                    } else {
                        json!({"from":"client","frame":{"type":"rst_stream","stream_id":id,"error_code":8}})
                    };
                    events.push(event);
                }
                rows.push(json!({"events":events}));
                expected.push((order, codes));
            }
        }
    }
    let input = json!({"kind":"grpc_exchange_trace","schema_version":1,"connections":rows});
    fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &value["exchange_summary"];
    assert_eq!(value["connections"], 54);
    assert_eq!(s["status_ok"], 36);
    assert_eq!(s["http_200_rpc_errors"], 36);
    let errors = expected
        .iter()
        .flat_map(|(_, codes)| *codes)
        .enumerate()
        .filter_map(|(i, code)| code.is_some_and(|c| c != 0).then_some(i))
        .collect::<Vec<_>>();
    assert_eq!(s["http_200_rpc_error_indexes"], json!(errors));
    assert_eq!(s["reset_without_status"], 36);
    assert_eq!(s["server"]["spanning_frames"], 108);
    assert_eq!(s["by_grpc_status"], json!({"0":36,"13":18,"14":18}));
    assert_eq!(
        value["transport"]["exchange_summary"]["multiplexed_connections"],
        54
    );
    for (i, (order, codes)) in expected.into_iter().enumerate() {
        let events = &value["transport"]["observations"][i]["events"];
        for (offset, which) in order.into_iter().enumerate() {
            let j = 6 + offset;
            let n = which / 2;
            let request_index = 2 * i + n;
            let request = &s["requests"][request_index];
            assert_eq!(request["connection_index"], i);
            assert_eq!(request["stream_id"], 2 * n + 1);
            assert_eq!(events[j]["request_index"], request_index);
            assert_eq!(request["grpc_status"], json!(codes[n]));
            if which % 2 == 0 {
                let message = &request["server"]["messages"][0];
                assert_eq!(message["started_at"], 2 + 3 * n);
                assert_eq!(message["completed_at"], j);
                assert_eq!(message["message_octets"], 2 * n + 1);
            } else if codes[n].is_some() {
                assert_eq!(request["status_at"], j);
                assert!(request.get("reset").is_none());
            } else {
                assert_eq!(request["reset"]["event_index"], j);
                assert_eq!(request["reset"]["from"], "client");
                assert!(request["status_at"].is_null());
            }
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn late_nonzero_status_is_not_hidden_by_the_limit_on_examples() {
    let sandbox = Sandbox::new("grpc-priority");
    let mut events = Vec::new();
    for id in (1..=35).step_by(2) {
        events.push(json!({"from":"client","frame":{"type":"request_headers","stream_id":id,"end_stream":true},"grpc_request":true}));
        events.push(json!({"from":"server","frame":{"type":"response_headers","stream_id":id,"status":200,"end_stream":true},
            "grpc_status":if id==35 {16}else{0}}));
    }
    let doc =
        json!({"kind":"grpc_exchange_trace","schema_version":1,"connections":[{"events":events}]});
    fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
    let out = invoke(&sandbox, false);
    assert!(out.status.success());
    let printed = String::from_utf8(out.stdout).unwrap();
    assert!(printed.contains("stream 35: HTTP 200, grpc-status 16 UNAUTHENTICATED"));
    assert_eq!(printed.matches("request[").count(), 5);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn bad_input_is_atomic_and_sanitized_in_both_output_modes() {
    let sandbox = Sandbox::new("grpc-input");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let out = invoke(&sandbox, true);
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, category, false, 2);
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(!text.contains("private") && !text.contains("4294967295"));
        text
    };
    let io = || check("evidence_grpc_read_failed", "io");
    let invalid = || check("evidence_grpc_report_invalid", "input");
    io();
    fs::write(&path, b"\xff").unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for (at, key) in [
        ("/connections/0/events/13", "grpc-message"),
        ("/connections/0/events/12/frame", "payload"),
        ("/connections/0/events/12/message_headers/0", "credentials"),
        ("/connections/0/events/9", "path"),
        ("/connections/0/events/13/frame", "metadata"),
    ] {
        let mut value: Value = serde_json::from_str(STATUS).unwrap();
        value.pointer_mut(at).unwrap()[key] = json!("private text");
        fs::write(&path, value.to_string()).unwrap();
        invalid();
        let out = invoke(&sandbox, false);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    }
    fs::write(
        &path,
        STATUS.replace("\"grpc_status\":0", "\"grpc_status\":17"),
    )
    .unwrap();
    let text = invalid();
    assert!(text.contains("connections[0]") && text.contains("events[13]"));
    #[cfg(unix)]
    {
        let target = sandbox.path("real");
        fs::write(&target, STATUS).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}
