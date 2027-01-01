use super::*;
use gewyvern::evidence::otlp::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!("../../docs/fixtures/", $name, "-synthetic.json"))
    };
}

const COMPLETED: &str = "--client-completed";
const REJECTED: &str = "--client-rejected-exports";

fn report_command(sandbox: &Sandbox) -> Command {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "otlp", "--report"])
        .arg(sandbox.path("private-report"));
    cmd
}

fn run(sandbox: &Sandbox, machine: bool) -> Output {
    let mut cmd = report_command(sandbox);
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
                assert!(report.get("completion_check").is_none());
                assert!(report.get("export_rejection_check").is_none());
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
                assert!(!text.contains("Client comparison:"));
                assert!(!text.contains("Rejection comparison:"));
                if raw == sample!("otlp-evidence-grpc") {
                    assert!(text.contains(
                        "Full success: 2 (warning only: 1); partial rejection: 1; all rejected: 1"
                    ));
                    assert!(text.contains("log records sent/accepted/rejected: 50/?/?"));
                    assert!(text.contains("spans sent/accepted/rejected: 10/8/2"));
                }
                if raw == sample!("otlp-evidence-http-gaps") {
                    assert!(text.contains("Known data points sent/accepted/rejected: ?/?/1"));
                    assert!(text.contains("Gap at connections[0]: awaiting_final"));
                    assert_eq!(text.matches("Unlinked ").count(), 4);
                    assert!(text.contains("socket transaction 17: signal mismatch"));
                    assert!(text.contains("Unresolved exports do not establish loss or timeout"));
                    assert!(text.contains("without a sent total"));
                }
                if raw == sample!("http2-evidence-gaps") {
                    assert!(text.contains("connections[0] gap: server sequence_discontinuity"));
                    assert!(text.contains("offset 25 bytes from expected"));
                    assert!(!text.contains("request["));
                }
                if raw == sample!("http2-evidence-unresolved") {
                    assert!(text.contains("request ended; no final response headers observed"));
                    assert!(!text.contains("Capture incomplete"));
                }
                if raw == sample!("grpc-evidence-partial") {
                    assert!(text.contains("gRPC transport gaps:"));
                    assert!(text.contains("Reset without status: 1"));
                    assert!(text.contains("1 partial"));
                    assert!(!text.contains("Capture incomplete"));
                }
                if raw == sample!("otlp-evidence-grpc-gaps") {
                    assert!(text.contains("gRPC transport gaps:"));
                    assert!(text.contains("Reset without status: 1"));
                    assert!(text.contains("unknown: 4"));
                    assert!(text.contains("Unresolved exports do not establish loss or timeout"));
                    assert!(!text.contains("without a sent total"));
                }
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn ambiguous_rpc_status_is_visible_but_not_an_otlp_ok() {
    let sandbox = Sandbox::new("otlp-ambiguous-status");
    for (upload_ended, reuse, ambiguous) in [
        (false, true, true),
        (false, false, false),
        (true, true, false),
    ] {
        let mut doc: Value = serde_json::from_str(sample!("otlp-evidence-grpc-early")).unwrap();
        let events = doc["source"]["connections"][0]["events"]
            .as_array_mut()
            .unwrap();
        events[4]["frame"]["end_stream"] = json!(upload_ended);
        if reuse {
            events.push(events[0].clone());
        }
        fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
        let out = report_command(&sandbox)
            .args([COMPLETED, "0", REJECTED, "0", "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let rpc = &report["transport"]["exchange_summary"];
        let exports = &report["exchange_summary"];
        let expected = usize::from(!ambiguous);
        assert_eq!(rpc["ambiguous"], usize::from(ambiguous));
        assert_eq!(rpc["status_ok"], expected);
        assert_eq!(exports["requests"][0]["link"]["grpc_status"], 0);
        assert_eq!(exports["grpc_ok"], rpc["status_ok"]);
        assert_eq!(exports["transport_success"], expected);
        assert_eq!(exports["unknown"], 1);
        assert_eq!(report["completion_check"]["relation"], "equal");
        assert_eq!(report["export_rejection_check"]["relation"], "equal");
        let out = run(&sandbox, false);
        assert_eq!(out.status.code(), Some(3));
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.contains(&format!(
                "grpc-status 0: {expected}; transport success: {expected}"
            )),
            "{text}"
        );
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn comparisons_count_linked_export_outcomes_not_items_or_transport_responses() {
    let sandbox = Sandbox::new("otlp-comparisons");
    let path = sandbox.path("private-report");
    let http = sample!("otlp-evidence-http");
    let http2 = sample!("otlp-evidence-http2");
    let grpc = sample!("otlp-evidence-grpc");
    let http_gaps = sample!("otlp-evidence-http-gaps");
    let grpc_gaps = sample!("otlp-evidence-grpc-gaps");
    let early = sample!("otlp-evidence-grpc-early");
    let equal = |n: u64| Some((n, n, "equal"));
    for (raw, completed, rejected, assessment) in [
        // HTTP: ignore the GET, count both errors and count the warning only once.
        // Two exports rejected 2 and 3 spans respectively, not five exports.
        (http, equal(6), equal(2), "observed"),
        (http, equal(6), Some((5, 2, "client_higher")), "gaps"),
        (http2, None, equal(1), "observed"),
        (http2, Some((7, 3, "client_higher")), None, "gaps"),
        (grpc, equal(5), None, "observed"),
        (grpc, Some((4, 5, "observed_higher")), equal(2), "gaps"),
        (grpc, None, Some((0, 2, "observed_higher")), "gaps"),
        // Only transaction 20 has a linked receipt, even without a sent count.
        (http_gaps, equal(1), equal(1), "gaps"),
        // Neither a rejection after reset nor an early reply completes an export.
        (grpc_gaps, equal(1), equal(0), "gaps"),
        (early, equal(0), equal(0), "gaps"),
    ] {
        fs::write(&path, raw).unwrap();
        let mut cmd = report_command(&sandbox);
        let mut expected = json!(diagnose(raw).unwrap());
        expected["assessment"] = json!(assessment);
        let exit = if assessment == "observed" { 0 } else { 3 };
        if let Some((client, observed, relation)) = rejected {
            cmd.arg(REJECTED).arg(client.to_string());
            expected["export_rejection_check"] = json!({
                "client_rejected_exports": client,
                "observed_rejected_exports": observed,
                "relation": relation,
                "absolute_difference": client.abs_diff(observed),
            });
        }
        cmd.arg("--json");
        if let Some((client, observed, relation)) = completed {
            let out = cmd.arg(COMPLETED).arg(client.to_string()).output().unwrap();
            evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
        } else {
            let out = cmd.output().unwrap();
            assert_eq!(out.status.code(), Some(exit), "{out:?}");
            assert!(out.stderr.is_empty());
            let actual: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(actual, expected);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn text_labels_only_the_requested_export_comparisons() {
    let sandbox = Sandbox::new("otlp-comparison-text");
    let path = sandbox.path("private-report");
    fs::write(path, sample!("otlp-evidence-grpc")).unwrap();
    for (args, exit, label) in [
        (&[COMPLETED, "5"][..], 0, "observed"),
        (&[REJECTED, "2"], 0, "observed"),
        (
            &[COMPLETED, "4"],
            3,
            "gaps; export completion counts differ",
        ),
        (
            &[COMPLETED, "5", REJECTED, "1"],
            3,
            "gaps; rejected-export counts differ",
        ),
        (
            &[REJECTED, "3", COMPLETED, "0"],
            3,
            "gaps; both client counts differ",
        ),
    ] {
        let out = report_command(&sandbox).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.starts_with(&format!("OTLP evidence: {label} (gRPC,")),
            "{text}"
        );
        assert!(!text.contains("Capture incomplete"), "{text}");
        for (label, flag) in [
            ("Client comparison:", COMPLETED),
            ("Rejection comparison:", REJECTED),
        ] {
            assert_eq!(text.contains(label), args.contains(&flag), "{text}");
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn transport_only_reports_are_validated_before_rejecting_either_comparison() {
    let sandbox = Sandbox::new("otlp-comparison-source");
    for (raw, field, bad) in [
        (
            sample!("http-evidence-timing"),
            "/connections/1/transactions/0/method",
            json!("private-method"),
        ),
        (
            sample!("http2-evidence-ordered"),
            "/connections/0/events/16/frame/last_stream_id",
            json!(2_147_483_648_u64),
        ),
        (
            sample!("grpc-evidence-status"),
            "/connections/0/events/13/grpc_status",
            json!(17),
        ),
    ] {
        let mut invalid: Value = serde_json::from_str(raw).unwrap();
        *invalid.pointer_mut(field).unwrap() = bad;
        for (input, code) in [
            (raw, "evidence_otlp_options_invalid"),
            (invalid.to_string().as_str(), "evidence_otlp_report_invalid"),
        ] {
            fs::write(sandbox.path("private-report"), input).unwrap();
            for args in [
                &[COMPLETED, "0"][..],
                &[REJECTED, "0"],
                &[COMPLETED, "0", REJECTED, "0"],
            ] {
                let out = report_command(&sandbox)
                    .args(args)
                    .arg("--json")
                    .output()
                    .unwrap();
                assert_eq!(out.status.code(), Some(2), "{field}: {out:?}");
                assert!(out.stdout.is_empty());
                assert_machine_error(&out, code, "input", false, 2);
                assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
            }
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn repeated_export_attempts_keep_late_rejection_kinds_and_counter_gaps_separate() {
    let sandbox = Sandbox::new("otlp-repeat-coverage");
    let mut doc: Value = serde_json::from_str(sample!("otlp-evidence-http")).unwrap();
    let mut row = doc["source"]["connections"][0].clone();
    let mut tx = row["transactions"][0].clone();
    tx["interim_statuses"] = json!([]);
    row["transactions"] = json!(vec![tx; 8]);
    row["transactions"][0]["status"] = json!(503);
    doc["source"]["connections"] = json!([row]);
    let at = |i| json!({"connection_index":0,"socket_transaction_index":17+i});
    doc["requests"] = json!(
        (0..8)
            .map(|i| json!({"at":at(i),"signal":"traces","sent_items":5}))
            .collect::<Vec<_>>()
    );
    // Four similar partial rejections, all rejected, a variable total and a warning.
    doc["responses"] = json!([2,2,2,2,5,2,0].into_iter().enumerate().map(|(i,n)|json!({
        "at":at(i+1),"signal":"traces","partial_success":{"rejected_spans":n,"message_present":true}
    })).collect::<Vec<_>>());
    let mut observed = [None, None];
    for (unknown, incomplete) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut doc = doc.clone();
        if unknown {
            doc["requests"][6]
                .as_object_mut()
                .unwrap()
                .remove("sent_items");
        }
        doc["source"]["incomplete"] = json!(incomplete);
        doc["source"]["counters"]["admission_failures"] = json!(if incomplete { 3 } else { 0 });
        fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
        let mut cmd = report_command(&sandbox);
        cmd.args([COMPLETED, "8", REJECTED, "6"]);
        let plain = cmd.output().unwrap();
        let machine = cmd.arg("--json").output().unwrap();
        for out in [&plain, &machine] {
            assert_eq!(
                out.status.code(),
                Some(if incomplete || unknown { 3 } else { 0 }),
                "{out:?}"
            );
            assert!(out.stderr.is_empty());
        }
        let text = String::from_utf8(plain.stdout).unwrap();
        for label in [
            "partial rejection",
            "all rejected",
            "full success with warning",
        ] {
            assert!(text.contains(label), "{label}: {text}");
        }
        assert_eq!(
            text.contains("rejections observed, total unknown"),
            unknown,
            "{text}"
        );
        assert_eq!(text.contains("without a sent total"), unknown, "{text}");
        assert!(!text.contains("Unresolved exports"), "{text}");
        assert_eq!(
            text.contains("Capture incomplete: counters only"),
            incomplete,
            "{text}"
        );
        let report: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(
            report["gap_connection_indexes"],
            if unknown { json!([0]) } else { json!([]) }
        );
        assert_eq!(report["transport"]["gap_connection_indexes"], json!([]));
        assert_eq!(report["transport"]["incomplete"], incomplete);
        assert_eq!(report["completion_check"]["relation"], "equal");
        assert_eq!(report["export_rejection_check"]["relation"], "equal");
        let s = &report["exchange_summary"];
        assert_eq!(s["partial_rejection"], if unknown { 4 } else { 5 });
        assert_eq!(s["all_rejected"], 1);
        assert_eq!(s["rejections_observed"], usize::from(unknown));
        assert_eq!(s["failure"], 1);
        assert_eq!(s["warning_only"], 1);
        assert_eq!(
            s["transport_success_with_rejections"],
            json!([1, 2, 3, 4, 5, 6])
        );
        assert_eq!(
            observed[usize::from(unknown)].get_or_insert_with(|| s.clone()),
            s
        );
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn stale_http_coverage_is_explained_without_reclassifying_exports() {
    let sandbox = Sandbox::new("otlp-http-coverage");
    let original = sample!("otlp-evidence-http");
    let mut source: Value = serde_json::from_str(original).unwrap();
    source["source"]["timing_summary"] = json!({
        "coverage":{"by_outcome":{"framed":1, "private-label":1}}
    });
    fs::write(sandbox.path("private-report"), source.to_string()).unwrap();
    let text = run(&sandbox, false);
    let machine = run(&sandbox, true);
    for output in [&text, &machine] {
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        assert!(output.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private-label"));
    }
    let display = String::from_utf8(text.stdout).unwrap();
    assert!(display.contains("Saved summary mismatch: timing_summary.coverage.by_outcome"));
    let report: Value = serde_json::from_slice(&machine.stdout).unwrap();
    assert_eq!(report["assessment"], "gaps");
    assert_eq!(report["gap_connection_indexes"], json!([]));
    assert_eq!(report["transport"]["incomplete"], false);
    assert_eq!(
        report["transport"]["summary_check"]["differing_fields"],
        json!(["timing_summary.coverage.by_outcome"])
    );
    assert_eq!(
        report["exchange_summary"],
        json!(diagnose(original).unwrap().exchange_summary)
    );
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
