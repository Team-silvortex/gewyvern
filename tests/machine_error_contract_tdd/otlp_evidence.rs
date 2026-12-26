use super::*;
use gewyvern::evidence::otlp::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!("../../docs/fixtures/", $name, "-synthetic.json"))
    };
}

fn run(sandbox: &Sandbox, machine: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "otlp", "--report"])
        .arg(sandbox.path("private-report"));
    if machine {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn options_and_help_run_before_startup() {
    evidence_cli::assert_report_options("otlp");
}

#[test]
fn guide_example_reports_exact_accepted_and_rejected_items() {
    let raw = include_str!("../../docs/otlp-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let sandbox = Sandbox::new("otlp-guide");
    fs::write(sandbox.path("private-report"), raw).unwrap();
    let out = run(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let export = &report["exchange_summary"]["requests"][0];
    assert_eq!(export["outcome"], "partial_rejection");
    assert_eq!(export["accepted_items"], "3");
    assert_eq!(export["rejected_items"], "2");
    assert_eq!(export["response"]["at"]["event_index"], 3);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn fixtures_match_the_library_and_never_boot_a_collector_or_rewrite_the_input() {
    let sandbox = Sandbox::new("otlp-reports");
    let path = sandbox.path("private-report");
    fs::write(sandbox.path("broken"), "[broken private").unwrap();
    for (raw, code, phrase) in [
        (
            sample!("otlp-evidence-http"),
            0,
            "socket transaction 20: HTTP 503 (HTTP error); export failed",
        ),
        (
            sample!("otlp-evidence-http-gaps"),
            3,
            "transaction not retained",
        ),
        (
            sample!("otlp-evidence-http2"),
            0,
            "stream 3: HTTP 200 (transport success); partial rejection",
        ),
        (
            sample!("otlp-evidence-grpc"),
            0,
            "HTTP 200, grpc-status 14 (gRPC error); export failed",
        ),
        (
            sample!("otlp-evidence-grpc-gaps"),
            3,
            "stream 1: after reset",
        ),
        (
            sample!("otlp-evidence-grpc-early"),
            3,
            "Gap: upload not complete at response",
        ),
        (sample!("http-evidence-timing"), 3, "Transport only"),
        (sample!("http-evidence-sequence"), 3, "Transport only"),
        (sample!("http-evidence-rolling"), 3, "Transport only"),
        (sample!("http-evidence-prefix"), 3, "Transport only"),
        (sample!("http2-evidence-server"), 3, "Transport only"),
        (sample!("http2-evidence-flow"), 3, "Transport only"),
        (sample!("http2-evidence-push"), 3, "Transport only"),
        (sample!("http2-evidence-resets"), 3, "Transport only"),
        (sample!("http2-evidence-ordered"), 3, "Transport only"),
        (sample!("http2-evidence-connection"), 3, "Transport only"),
        (sample!("http2-evidence-gaps"), 3, "Transport only"),
        (sample!("http2-evidence-unresolved"), 3, "Transport only"),
        (sample!("grpc-evidence-status"), 3, "Transport only"),
        (sample!("grpc-evidence-streaming"), 3, "Transport only"),
        (sample!("grpc-evidence-resets"), 3, "Transport only"),
        (sample!("grpc-evidence-partial"), 3, "Transport only"),
        (sample!("grpc-evidence-unresolved"), 3, "Transport only"),
    ] {
        fs::write(&path, raw).unwrap();
        for machine in [true, false] {
            let out = run(&sandbox, machine);
            assert_eq!(out.status.code(), Some(code), "{phrase}: {out:?}");
            assert!(out.stderr.is_empty());
            let text = String::from_utf8(out.stdout).unwrap();
            for hidden in [
                "private",
                "/sys/fs/",
                "827001",
                "53120",
                "socket_cookie",
                "local_port",
                "error_message",
                "payload_bytes",
            ] {
                assert!(!text.contains(hidden), "{hidden}");
            }
            if machine {
                let report: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(report["kind"], "otlp_evidence");
                assert_eq!(report, json!(diagnose(raw).unwrap()));
                assert_eq!(
                    report.get("exchange_summary").is_none(),
                    phrase == "Transport only"
                );
                if raw == sample!("otlp-evidence-grpc-early") {
                    let s = &report["exchange_summary"];
                    assert_eq!(s["transport_success"], 1);
                    assert_eq!(s["unknown"], 1);
                    assert_eq!(s["full_success"], 0);
                    assert_eq!(s["unlinked"][0]["issue"], "incomplete_upload");
                    assert_eq!(s["unlinked"][0]["at"]["event_index"], 3);
                    let req = &s["requests"][0];
                    assert_eq!(req["issue"], "incomplete_upload");
                    assert!(req.get("response").is_none());
                    assert!(req["accepted_items"].is_null() && req["rejected_items"].is_null());
                }
            } else {
                assert!(text.contains(phrase), "{phrase}: {text}");
                if raw == sample!("otlp-evidence-grpc") {
                    assert!(text.contains(
                        "Full success: 2 (warning only: 1); partial rejection: 1; all rejected: 1"
                    ));
                    assert!(text.contains("log records sent/accepted/rejected: 50/?/?"));
                    assert!(text.contains("spans sent/accepted/rejected: 10/8/2"));
                }
                if raw == sample!("otlp-evidence-http-gaps") {
                    assert!(text.contains("Known data points sent/accepted/rejected: ?/?/1"));
                }
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn concurrent_exports_of_the_same_signal_join_by_event_not_by_reply_order() {
    let sandbox = Sandbox::new("otlp-pairs");
    let mut rows = Vec::new();
    let mut starts = Vec::new();
    let mut replies = Vec::new();
    let mut expected = Vec::new();
    // Every pair of success, warning, partial, all rejected, error and reset.
    for left in 0..6 {
        for right in 0..6 {
            let i = rows.len();
            let mut events = Vec::new();
            let at = |id, j| json!({"connection_index":i,"stream_id":id,"event_index":j});
            for (id, result) in [(1, left), (3, right)] {
                let position = at(id, events.len());
                starts.push(json!({"at":position,"signal":"traces","sent_items":id+4}));
                expected.push((id, result));
                events.push(json!({"from":"client","frame":{"type":"request_headers","stream_id":id,"end_stream":false},"grpc_request":true}));
                events.push(json!({"from":"client","frame":{"type":"data","stream_id":id,"data_octets":101,
                    "flow_controlled_octets":101,"end_stream":true},"message_headers":[{"compressed":false,"message_octets":96}]}));
                events.push(json!({"from":"server","frame":{"type":"response_headers","stream_id":id,"status":200,"end_stream":false}}));
            }
            for (id, result) in [(3, right), (1, left)] {
                if result == 5 {
                    events.push(json!({"from":"client","frame":{"type":"rst_stream","stream_id":id,"error_code":8}}));
                    continue;
                }
                if result != 4 {
                    let mut reply = json!({"at":at(id, events.len()), "signal":"traces"});
                    if result > 0 {
                        let rejected = match result {
                            1 => 0,
                            2 => id,
                            _ => id + 4,
                        };
                        reply["partial_success"] =
                            json!({"rejected_spans":rejected,"message_present":true});
                    }
                    replies.push(reply);
                    let n = if result == 0 { 0 } else { 12 };
                    events.push(json!({"from":"server","frame":{"type":"data","stream_id":id,"data_octets":5+n,
                        "flow_controlled_octets":5+n,"end_stream":false},"message_headers":[{"compressed":false,"message_octets":n}]}));
                }
                events.push(
                    json!({"from":"server","frame":{"type":"trailers","stream_id":id},
                    "grpc_status":if result==4 {13} else {0}}),
                );
            }
            rows.push(json!({"events":events}));
        }
    }
    starts.reverse();
    replies.rotate_left(3);
    let doc = json!({"kind":"otlp_exchange_trace","schema_version":1,
        "source":{"kind":"grpc_exchange_trace","schema_version":1,"connections":rows},
        "requests":starts,"responses":replies});
    fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
    let out = run(&sandbox, true);
    assert_eq!(out.status.code(), Some(3));
    assert!(out.stderr.is_empty());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &report["exchange_summary"];
    assert_eq!(s["transport_success"], 48);
    assert_eq!(s["full_success"], 24);
    for key in [
        "warning_only",
        "partial_rejection",
        "all_rejected",
        "failure",
        "unknown",
    ] {
        assert_eq!(s[key], 12, "{key}");
    }
    assert_eq!(s["unlinked"], json!([]));
    for (i, (id, result)) in expected.into_iter().enumerate() {
        let r = &s["requests"][i];
        assert_eq!(r["link"]["request_index"], i);
        assert_eq!(r["link"]["request_at"]["stream_id"], id);
        assert_eq!(r["request_marker_index"], 71 - i);
        let outcome = [
            "full_success",
            "full_success",
            "partial_rejection",
            "all_rejected",
            "failure",
            "unknown",
        ][result];
        assert_eq!(r["outcome"], outcome);
        if result < 4 {
            let n = match result {
                0 | 1 => 0,
                2 => id,
                _ => id + 4,
            };
            assert_eq!(r["rejected_items"], n.to_string());
            assert_eq!(r["accepted_items"], (id + 4 - n).to_string());
            let j = r["response"]["at"]["event_index"].as_u64().unwrap() as usize;
            assert_eq!(
                report["transport"]["transport"]["observations"][i / 2]["events"][j]["request_index"],
                i
            );
        } else {
            assert!(r["rejected_items"].is_null() && r["accepted_items"].is_null());
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn malformed_or_private_inputs_fail_before_any_summary_is_printed() {
    let sandbox = Sandbox::new("otlp-invalid");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let out = run(&sandbox, true);
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, category, false, 2);
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(!stderr.contains("private") && !stderr.contains("827001"));
        stderr
    };
    let io = || check("evidence_otlp_read_failed", "io");
    let invalid = || check("evidence_otlp_report_invalid", "input");
    io();
    fs::write(&path, b"\xff").unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for (at, key) in [
        ("", "headers"),
        ("/requests/0", "resource"),
        ("/responses/0", "body"),
        ("/responses/0/partial_success", "error_message"),
        ("/source/connections/0/events/12", "grpc-message"),
    ] {
        let mut value: Value = serde_json::from_str(sample!("otlp-evidence-grpc")).unwrap();
        value.pointer_mut(at).unwrap()[key] = json!("private text");
        fs::write(&path, value.to_string()).unwrap();
        invalid();
        let human = run(&sandbox, false);
        assert_eq!(human.status.code(), Some(2));
        assert!(human.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&human.stderr).contains("private"));
    }
    let mut bad: Value = serde_json::from_str(sample!("otlp-evidence-http")).unwrap();
    bad["responses"][3]["partial_success"]["rejected_data_points"] = json!(101);
    fs::write(&path, bad.to_string()).unwrap();
    assert!(invalid().contains("responses[3]"));
    #[cfg(unix)]
    {
        let target = sandbox.path("real");
        fs::write(&target, sample!("otlp-evidence-http")).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}
