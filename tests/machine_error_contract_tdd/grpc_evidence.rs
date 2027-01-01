use super::*;
use gewyvern::evidence::grpc::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!("../../docs/fixtures/", $name, "-synthetic.json"))
    };
}
const STATUS: &str = sample!("grpc-evidence-status");
const RESETS: &str = sample!("grpc-evidence-resets");
const UNRESOLVED: &str = sample!("grpc-evidence-unresolved");
const PARTIAL: &str = sample!("grpc-evidence-partial");
const HTTP2_ORDERED: &str = sample!("http2-evidence-ordered");
const HTTP2_GAPS: &str = sample!("http2-evidence-gaps");

fn invoke(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .gewyvern_command()
        .env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "grpc", "--report"])
        .arg(sandbox.path("private-report"))
        .args(args)
        .output()
        .unwrap()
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
    let out = invoke(&sandbox, &["--json"]);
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
fn client_completed_requires_one_unsigned_count_and_a_grpc_trace() {
    let sandbox = Sandbox::new("grpc-client-options");
    let path = sandbox.path("private-report");
    let help = sandbox
        .gewyvern_command()
        .args(["evidence", "grpc", "--help"])
        .output()
        .unwrap();
    assert!(help.status.success() && help.stderr.is_empty());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--client-completed"));

    let reject = |args: &[&str]| {
        let out = invoke(&sandbox, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, "evidence_grpc_options_invalid", "input", false, 2);
        let error = String::from_utf8_lossy(&out.stderr);
        for hidden in [
            "private",
            "18446744073709551616",
            "853920001",
            "82008",
            "45222",
        ] {
            assert!(!error.contains(hidden), "leaked {hidden}");
        }
    };
    fs::write(&path, STATUS).unwrap();
    for value in ["+3", "private-count", "18446744073709551616"] {
        reject(&["--client-completed", value, "--json"]);
    }
    reject(&["--json", "--client-completed"]);
    reject(&[
        "--client-completed",
        "3",
        "--json",
        "--client-completed",
        "3",
    ]);
    for raw in [HTTP2_GAPS, HTTP2_ORDERED] {
        fs::write(&path, raw).unwrap();
        reject(&["--client-completed", "853920001", "--json"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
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
        (RESETS, 0, "client RST_STREAM code 8"),
        (
            UNRESOLVED,
            3,
            "Unlinked connections[0].events[4]: server stream 1 (after reset)",
        ),
        (PARTIAL, 3, "2/4294967295 body octets"),
        (sample!("http2-evidence-server"), 3, "Transport only"),
        (sample!("http2-evidence-resets"), 3, "Transport only"),
        (sample!("http2-evidence-push"), 3, "Transport only"),
        (sample!("http2-evidence-flow"), 3, "Transport only"),
        (HTTP2_ORDERED, 3, "no RPC observations"),
        (
            sample!("http2-evidence-connection"),
            3,
            "no RPC observations",
        ),
        (sample!("http2-evidence-unresolved"), 3, "gaps"),
        (HTTP2_GAPS, 3, "gaps"),
        (
            r#"{"kind":"grpc_exchange_trace","schema_version":1,"connections":[]}"#,
            3,
            "no RPC observations",
        ),
    ] {
        fs::write(&path, raw).unwrap();
        for machine in [true, false] {
            let out = invoke(&sandbox, if machine { &["--json"] } else { &[] });
            assert_eq!(out.status.code(), Some(code), "{phrase}: {out:?}");
            assert!(out.stderr.is_empty());
            let text = String::from_utf8(out.stdout).unwrap();
            for hidden in [
                "private",
                "82006",
                "82008",
                "82009",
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
                assert!(result.get("completion_check").is_none());
                if raw == HTTP2_GAPS {
                    assert_eq!(result["scope"], "transport_only");
                    assert_eq!(result["gap_connection_indexes"], json!([0]));
                    assert!(result.get("exchange_summary").is_none());
                }
                assert_eq!(result, json!(diagnose(raw).unwrap()));
            } else {
                assert!(text.contains(phrase), "{phrase}: {text}");
                assert!(!text.contains("Client comparison:"));
                if raw == STATUS {
                    assert!(text.contains("HTTP 200, grpc-status 13 INTERNAL"));
                    assert!(text.contains("grpc-status 14 UNAVAILABLE (trailers-only"));
                } else if raw == RESETS {
                    assert!(text.contains("Reset without status: 2"));
                    assert_eq!(text.matches("Reset after terminal status").count(), 1);
                } else if raw == sample!("http2-evidence-resets") {
                    assert!(
                        text.contains("connections[0].client.events[0] Client RST_STREAM stream 1")
                    );
                    assert!(
                        text.contains("connections[1].server.events[1] Server RST_STREAM stream 1")
                    );
                    assert!(!text.contains("reset without status") && !text.contains("request["));
                } else if raw == sample!("http2-evidence-server") {
                    assert!(text.contains("client not captured"));
                    assert!(!text.contains("client/server resets 0/"));
                } else if raw == HTTP2_GAPS {
                    for part in ["Transport only", "Capture incomplete", "connections[0]"] {
                        assert!(text.contains(part), "{part}: {text}");
                    }
                    assert!(!text.contains("request[") && !text.contains("grpc-status 0:"));
                }
            }
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_counts_linked_terminal_statuses_without_rewriting_evidence() {
    let sandbox = Sandbox::new("grpc-client");
    let path = sandbox.path("private-report");
    fs::write(sandbox.path("broken"), "[broken private").unwrap();
    for (raw, client, observed, relation, assessment, exit) in [
        // One OK and two errors on HTTP 200, including a trailers-only response.
        (STATUS, 3, 3, "equal", "observed", 0),
        (STATUS, u64::MAX, 3, "client_higher", "gaps", 3),
        // A reset after status 7 preserves it; two standalone resets add nothing.
        (RESETS, 0, 2, "observed_higher", "gaps", 3),
        // Four unlinked codes, including one after reset, complete no requests.
        (UNRESOLVED, 0, 0, "equal", "gaps", 3),
        (PARTIAL, 1, 1, "equal", "gaps", 3),
    ] {
        fs::write(&path, raw).unwrap();
        let out = invoke(
            &sandbox,
            &["--client-completed", &client.to_string(), "--json"],
        );
        let mut expected = json!(diagnose(raw).unwrap());
        expected["assessment"] = json!(assessment);
        evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn transport_preview_keeps_late_resets_after_repeated_goaway() {
    let sandbox = Sandbox::new("grpc-late-transport-resets");
    let mut raw: Value = serde_json::from_str(sample!("http2-evidence-resets")).unwrap();
    let mut row = raw["connections"][0].clone();
    row["client"]["events"] = json!([]);
    for i in 0..5 {
        row["socket_cookie"] = json!((95000 + i).to_string());
        raw["connections"]
            .as_array_mut()
            .unwrap()
            .insert(0, row.clone());
    }
    fs::write(sandbox.path("private-report"), raw.to_string()).unwrap();
    let out = invoke(&sandbox, &[]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for part in [
        "Transport only",
        "GOAWAY last stream 3",
        "connections[5].client.events[0] Client RST_STREAM stream 1",
        "connections[6].server.events[1] Server RST_STREAM stream 1",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(text.matches(".events[").count(), 4);
    assert!(!text.contains("request["));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn unlinked_preview_keeps_a_late_code_after_reset_without_counting_it() {
    let sandbox = Sandbox::new("grpc-late-unlinked");
    let mut raw: Value = serde_json::from_str(UNRESOLVED).unwrap();
    let orphan = json!({"events":[raw["connections"][1]["events"][0]]});
    let mut rows = vec![orphan; 4];
    rows.push(raw["connections"][0].take());
    raw["connections"] = Value::Array(rows);
    fs::write(sandbox.path("private-report"), raw.to_string()).unwrap();
    let out = invoke(&sandbox, &["--client-completed", "0"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("unlinked markers: 5") && text.contains("equal counts"),
        "{text}"
    );
    assert_eq!(text.matches("Unlinked connections[").count(), 4);
    assert!(
        text.contains(
            "Unlinked connections[4].events[4]: server stream 1 (after reset), grpc-status 0"
        ),
        "{text}"
    );
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn partial_preview_keeps_both_message_stages_despite_equal_status_totals() {
    let sandbox = Sandbox::new("grpc-partial-stages");
    let mut raw: Value = serde_json::from_str(PARTIAL).unwrap();
    let mut row = raw["connections"][0].take();
    row["events"].as_array_mut().unwrap().truncate(5);
    let mut rows = vec![row.clone(); 4];
    row["events"][3]["message_headers"][0]["message_octets"] = json!(5);
    rows.push(row);
    raw["connections"] = Value::Array(rows);
    fs::write(sandbox.path("private-report"), raw.to_string()).unwrap();
    let out = invoke(&sandbox, &["--client-completed", "5"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("equal counts") && text.contains("3/5 prefix octets"),
        "{text}"
    );
    assert!(text.contains("3/5 body octets"), "{text}");
    assert_eq!(text.matches("  request[").count(), 4);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn a_reset_after_a_statusless_response_does_not_erase_the_gap() {
    let sandbox = Sandbox::new("grpc-end-then-reset");
    let events = json!([
        {"from":"client","frame":{"type":"request_headers","stream_id":1,"end_stream":false},"grpc_request":true},
        {"from":"server","frame":{"type":"response_headers","stream_id":1,"status":200,"end_stream":true}},
        {"from":"server","frame":{"type":"rst_stream","stream_id":1,"error_code":8}}
    ]);
    let input =
        json!({"schema_version":1,"kind":"grpc_exchange_trace","connections":[{"events":events}]});
    fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
    let out = invoke(&sandbox, &["--client-completed", "0", "--json"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &data["exchange_summary"];
    assert_eq!(s["requests"][0]["reset"]["event_index"], 2);
    assert_eq!(s["missing_status"], 1);
    assert_eq!(s["reset_without_status"], 0);
    assert_eq!(data["completion_check"]["relation"], "equal");
    assert_eq!(data["assessment"], "gaps");
    assert_eq!(
        data["transport"]["exchange_summary"]["response_ended_then_reset"],
        1
    );
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn an_early_rpc_result_is_not_a_completed_upload_or_a_capture_gap() {
    let sandbox = Sandbox::new("grpc-open-upload");
    let mut raw: Value = serde_json::from_str(STATUS).unwrap();
    let events = json!([
        {"from":"client","frame":{"type":"request_headers","stream_id":1,"end_stream":false},"grpc_request":true},
        {"from":"server","frame":{"type":"response_headers","stream_id":1,"status":200,"end_stream":true},"grpc_status":7}
    ]);
    raw["connections"] = json!([{"events":events}]);
    fs::write(sandbox.path("private-report"), raw.to_string()).unwrap();
    let out = invoke(&sandbox, &["--client-completed", "1"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for detail in [
        "equal counts",
        "grpc-status 7",
        "pending: 0",
        "HTTP/2 still pending: 1",
        "response ended; request end not observed",
    ] {
        assert!(text.contains(detail), "{detail}: {text}");
    }
    assert!(!text.contains("Capture incomplete"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_text_keeps_rpc_details_and_does_not_infer_loss() {
    let sandbox = Sandbox::new("grpc-client-text");
    fs::write(sandbox.path("private-report"), STATUS).unwrap();
    for (count, exit) in [("3", 0), ("7", 3), ("0", 3)] {
        let out = invoke(&sandbox, &["--client-completed", count]);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("HTTP 200 with nonzero grpc-status: 2"));
        assert!(text.contains("grpc-status 14 UNAVAILABLE (trailers-only"));
        let comparison = text
            .lines()
            .find(|line| line.contains("Client comparison:"))
            .unwrap();
        assert!(
            comparison.contains(count) && comparison.contains('3'),
            "{text}"
        );
        if count != "3" {
            assert!(text.contains("not a loss count"), "{text}");
        }
        assert!(!text.contains("private"));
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
    let out = invoke(&sandbox, &["--json"]);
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
    let out = invoke(&sandbox, &[]);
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
        let out = invoke(&sandbox, &["--json"]);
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
        let out = invoke(&sandbox, &[]);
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
