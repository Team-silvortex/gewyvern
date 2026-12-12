use super::{
    BODY, EOF, METHODS, PENDING, PHASES, REUSE, TIMING, UPLOAD, check_extensions, report_hash,
};
use serde_json::{Value, json};

#[test]
fn http_timing_keeps_reuse_upload_wait_and_response_intervals_separate() {
    let proof = PHASES.get();
    let samples = proof["observations"]["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 2);
    for sample in samples {
        let recovery = &sample["recovery"];
        let tx = &recovery["transactions"];
        assert!(tx[0]["reuse_idle_ns"].is_null());
        assert_eq!(tx[0]["status"], 200);
        assert_eq!(tx[1]["status"], 203);
        assert_eq!(tx[2]["status"], 404);
        for field in [
            "reuse_idle_ns",
            "request_body_ns",
            "final_ttfb_ns",
            "response_body_ns",
        ] {
            let bounds = &recovery["client_bounds_ns"][field];
            let min = bounds[0].as_u64().unwrap();
            let max = bounds[1].as_u64().unwrap();
            let measured = tx[1][field].as_u64().unwrap();
            assert!(min > 0 && (min..=max).contains(&measured), "{field}");
        }
        let controls = &sample["controls"];
        for (name, field) in [
            ("split-patch", "request_headers_ns"),
            ("upload-resume", "request_body_ns"),
            ("header-retry", "response_headers_ns"),
            ("body-retry", "response_body_ns"),
            ("empty-body", "response_body_ns"),
        ] {
            assert!(
                controls[name][field].as_u64().unwrap() >= 80_000_000,
                "{name}"
            );
        }
        assert_eq!(controls["continue"]["interim_statuses"], json!([100, 103]));
        assert!(controls["continue"]["final_ttfb_ns"].as_u64().unwrap() >= 60_000_000);
        assert_eq!(controls["header-retry"]["response_body_ns"], 0);
        assert_eq!(controls["body-retry"]["reuse_idle_ns"], Value::Null);
        for field in [
            "status",
            "final_ttfb_ns",
            "response_headers_ns",
            "response_body_ns",
        ] {
            assert_eq!(controls["reuse-response"].get(field), Some(&Value::Null));
        }
    }
}

#[test]
fn http_reuse_separates_idle_from_incomplete_progress_and_checks_both_clock_bounds() {
    let proof = REUSE.get();
    let groups = &proof["added"]["timing"]["/cases"];
    let samples = &proof["observations"]["samples"];
    assert_eq!(proof["checks"]["timing_runs"], 2);
    for (name, phase, outcome) in [
        ("idle", "idle", "framed"),
        ("wait", "awaiting_final", "awaiting_final"),
        ("upload", "upload", "partial_request"),
        ("response", "response_body", "partial_response"),
        ("recovered", "idle", "framed"),
    ] {
        let group = &groups[format!("timing-reuse-{name}")];
        let case = format!("reuse-{name}");
        let row = &group["cases"][&case];
        let pending = phase != "idle";
        assert_eq!(group["exit"], if pending { 3 } else { 0 });
        assert_eq!(group["incomplete"], pending);
        for check in [
            "detached",
            "zero_counters",
            "private_fields_absent",
            "elapsed_bounds_checked",
        ] {
            assert_eq!(group[check], true);
        }
        assert_eq!(row["outcome"], outcome);
        assert_eq!(row["open_phases"], json!([phase]));
        assert_eq!(
            row["pending_signal"].as_str(),
            pending.then_some("open_at_stop")
        );
        assert_eq!(row["transactions"][0], json!(["POST", [], 200]));
        let finals: Vec<_> = row["transactions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tx| tx[2].as_u64())
            .collect();
        assert_eq!(row["client_statuses"], json!(finals));
        assert_eq!(row.get("upload_progress").is_some(), name == "upload");
        assert_eq!(row.get("body_progress").is_some(), name == "response");
        let runs = samples[&case].as_array().unwrap();
        assert_eq!(runs.len(), 2);
        for run in runs {
            let bounds = &run["client_bounds_ns"];
            let min = bounds[0].as_u64().unwrap();
            let max = bounds[1].as_u64().unwrap();
            assert!(min > 0 && (min..=max).contains(&run["quiet_ns"].as_u64().unwrap()));
            if name == "recovered" {
                assert_eq!(finals, [200, 203, 404]);
                assert!(run["final_ttfb_ns"][1].as_u64().unwrap() >= 80_000_000);
            }
        }
    }
}

#[test]
fn http_upload_progress_never_advances_the_transaction_queue() {
    let proof = UPLOAD.get();
    let added = &proof["added"]["timing"];
    let groups = &added["/cases"];
    for group in groups.as_object().unwrap().values() {
        assert_eq!(group["exit"], 3);
        for check in [
            "incomplete",
            "detached",
            "private_fields_absent",
            "zero_counters",
            "elapsed_bounds_checked",
        ] {
            assert_eq!(group[check], true);
        }
        for row in group["cases"].as_object().unwrap().values() {
            assert!(
                row["transactions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|tx| tx[0] == "GET")
            );
            let upload = &row["upload_progress"];
            assert!(upload.is_object());
            assert!(upload.get("status").is_none() && upload.get("final_ttfb_ns").is_none());
        }
    }
    let proxy = &groups["timing-upload-caddy"]["cases"]["upload-proxy"];
    assert_eq!(proxy["transactions"], json!([]));
    assert_eq!(proxy["pending_signal"], "open_at_stop");
    assert_eq!(proxy["upload_progress"]["observed_bytes"], 8192);
    assert_eq!(proxy["upload_progress"]["remaining_bytes"], 8192);
    let cases = &groups["timing-upload"]["cases"];
    let overlap = &cases["upload-overlap"];
    assert_eq!(overlap["body_progress"]["observed_bytes"], 3);
    assert_eq!(overlap["upload_progress"]["observed_bytes"], 5);
    assert_eq!(overlap["transactions"], json!([["GET", [], null]]));
    let reject = &cases["upload-reject"];
    assert_eq!(reject["pending_signal"], "early_error_headers");
    assert_eq!(reject["upload_progress"]["interim_statuses"], json!([100]));
    assert_eq!(reject["transactions"], json!([["GET", [], 204]]));
    let resumed = &added["/cases/timing-wire/cases"]["upload-resume"];
    assert_eq!(
        resumed,
        &json!({"outcome":"framed","transactions":[["PATCH",[100],201],["GET",[],204]]})
    );
    let sample = &proof["observations"]["upload_resume"];
    assert!(
        sample["ttfb_ns"][0].as_u64().unwrap() <= sample["after_resume_bound_ns"].as_u64().unwrap()
    );
}

#[test]
fn http_interrupted_body_counts_do_not_commit_a_final_status_or_count_framing() {
    let proof = BODY.get();
    let timing = &proof["added"]["timing"];
    let groups = &timing["/cases"];
    for group in groups.as_object().unwrap().values() {
        assert_eq!(group["exit"], 3);
        assert_eq!(group["incomplete"], true);
        for check in [
            "detached",
            "zero_counters",
            "private_fields_absent",
            "elapsed_bounds_checked",
        ] {
            assert_eq!(group[check], true);
        }
    }
    let fixed =
        json!({"framing":"content_length","phase":"data","observed_bytes":5,"remaining_bytes":4});
    let chunk =
        json!({"framing":"chunked","phase":"data","observed_bytes":5,"chunk_remaining_bytes":4});
    let cases = &groups["timing-body"]["cases"];
    for (suffix, signal) in [
        ("fin", "server_fin"),
        ("server-reset", "server_reset"),
        ("client-reset", "client_reset"),
    ] {
        for (kind, progress) in [("fixed", &fixed), ("chunk", &chunk)] {
            let row = &cases[format!("{kind}-{suffix}")];
            assert_eq!(row["outcome"], "partial_response");
            assert_eq!(row["pending_signal"], signal);
            assert_eq!(&row["body_progress"], progress);
            assert_eq!(
                row["transactions"],
                json!([["GET", [], 204], ["GET", [], null]])
            );
        }
    }
    for (name, phase) in [
        ("chunk-delimiter", "chunk_delimiter"),
        ("chunk-extension", "chunk_size"),
        ("chunk-trailers", "trailers"),
    ] {
        assert_eq!(
            cases[name]["body_progress"],
            json!({"framing":"chunked","phase":phase,"observed_bytes":3})
        );
    }
    let proxy = &groups["timing-caddy-cut"]["cases"]["proxy-cut"];
    assert_eq!(proxy["pending_signal"], "server_fin");
    assert_eq!(proxy["body_progress"], fixed);
    assert_eq!(proxy["transactions"], json!([["POST", [], null]]));
    let held = &groups["timing-body-wait"]["cases"]["chunk-wait"];
    assert_eq!(held["pending_signal"], "open_at_stop");
    assert_eq!(held["body_progress"], chunk);
    let retry = &timing["/cases/timing-wire/cases"]["body-retry"];
    assert_eq!(
        retry,
        &json!({"outcome":"framed","transactions":[["GET",[],204],["GET",[],200],["GET",[],204]]})
    );
    let sample = &proof["observations"]["body_retry"];
    assert!(sample["ttfb_ns"][1].as_u64().unwrap() <= sample["before_pause_ns"].as_u64().unwrap());
}

fn check_pending_signals(mut timing: Value, mut eof: Value) {
    let evidence = PENDING.get();
    let delta = &evidence["report_delta"];
    let checks = &evidence["checks"];
    eof["product"] = delta["product"].clone();
    eof["cases"]["timing"]["eof-pipeline"]["cases"]["pending"]["pending_signal"] =
        delta["eof_pipeline_pending_signal"].clone();
    assert_eq!(delta["eof_pipeline_pending_signal"], "server_fin");
    assert_eq!(report_hash(eof.clone()), checks["eof_summary_sha256"]);
    check_extensions("eof", eof);

    timing["product"] = delta["product"].clone();
    let groups = &mut timing["cases"];
    for (name, group) in delta["added_groups"].as_object().unwrap() {
        assert!(groups.get(name).is_none());
        assert_eq!(group["exit"], 3);
        assert_eq!(group["incomplete"], true);
        for check in [
            "detached",
            "zero_counters",
            "private_fields_absent",
            "elapsed_bounds_checked",
        ] {
            assert_eq!(group[check], true);
        }
        groups[name] = group.clone();
    }
    for (group, cases) in delta["added_cases"].as_object().unwrap() {
        for (name, row) in cases.as_object().unwrap() {
            assert!(groups[group]["cases"].get(name).is_none());
            groups[group]["cases"][name] = row.clone();
        }
    }
    for (name, signal) in delta["timing_error_signals"].as_object().unwrap() {
        groups["timing-errors"]["cases"][name]["pending_signal"] = signal.clone();
    }
    for (group, case, signal) in [
        ("timing-errors", "client-reset", "client_reset"),
        ("timing-errors", "server-reset", "server_reset"),
        ("timing-half", "half-close", "client_fin_only"),
        ("timing-wait", "read-timeout", "open_at_stop"),
    ] {
        let row = &groups[group]["cases"][case];
        assert_eq!(row["pending_signal"], signal);
        assert_eq!(row["outcome"], "awaiting_final");
        assert_eq!(
            row["transactions"],
            json!([["GET", [], 204], ["GET", [], null]])
        );
    }
    let errors = &groups["timing-errors"]["cases"];
    assert_eq!(errors["pending"]["pending_signal"], "server_fin");
    for name in ["early-final", "patch-early-final"] {
        assert_eq!(errors[name]["pending_signal"], "early_error_headers");
        assert_eq!(errors[name]["transactions"][0][2], Value::Null);
    }
    let server = &groups["timing-caddy"]["cases"]["timeout-status"];
    assert_eq!(server["client_statuses"], json!([408, 504, 413, 200]));
    assert_eq!(
        server["transactions"],
        json!([
            ["GET", [], 408],
            ["GET", [], 504],
            ["PUT", [], 413],
            ["GET", [], 200]
        ])
    );
    assert_eq!(
        groups["timing-wire"]["cases"]["read-retry"]["transactions"],
        json!([["GET", [], 204], ["GET", [], 200]])
    );
    let sample = &evidence["observations"];
    assert!(
        sample["recovered_final_ttfb_ns"].as_u64().unwrap()
            >= sample["read_timeout_ms"].as_u64().unwrap() * 1_000_000
    );
    assert_eq!(report_hash(timing.clone()), checks["summary_sha256"]);
    check_extensions("timing", timing);
}

#[test]
fn http_methods_preserve_pipeline_order_and_bound_final_times() {
    let evidence = METHODS.get();
    let checks = &evidence["checks"];
    let delta = &evidence["report_delta"];
    let mut eof = EOF.get()["report"].clone();
    eof["product"] = delta["product"].clone();
    assert_eq!(report_hash(eof.clone()), checks["eof_summary_sha256"]);

    let mut timing = TIMING.get()["report"].clone();
    timing["product"] = delta["product"].clone();
    // OPTIONS * moved from the unsupported control into two positive cases.
    let old = timing["cases"]["timing-errors"]["cases"]
        .as_object_mut()
        .unwrap()
        .remove("unsupported")
        .unwrap();
    assert_eq!(
        old,
        json!({"outcome":"unsupported_framing","transactions":[]})
    );
    let added = &delta["added_cases"];
    let mut count = 0;
    for (group, entries) in added.as_object().unwrap() {
        let cases = timing["cases"][group]["cases"].as_object_mut().unwrap();
        for (name, row) in entries.as_object().unwrap() {
            assert!(cases.insert(name.clone(), row.clone()).is_none());
        }
        count += cases.len();
    }
    assert_eq!(checks["timing_connections"], count);
    assert_eq!(report_hash(timing.clone()), checks["summary_sha256"]);
    check_pending_signals(timing, eof);

    let caddy = &added["timing-caddy"];
    for (name, methods, statuses) in [
        (
            "methods",
            &["PUT", "PATCH", "DELETE", "OPTIONS", "HEAD", "GET"][..],
            json!([201, 409, 410, 200, 404, 503]),
        ),
        ("server-options", &["OPTIONS", "GET"][..], json!([200, 404])),
    ] {
        let case = &caddy[name];
        assert_eq!(case["client_statuses"], statuses);
        assert_eq!(case["outcome"], "framed");
        for (i, method) in methods.iter().enumerate() {
            assert_eq!(case["transactions"][i], json!([method, [], statuses[i]]));
        }
    }
    let wire = &added["timing-wire"];
    assert_eq!(
        wire["split-patch"]["transactions"],
        json!([["PATCH", [], 204], ["OPTIONS", [], 204], ["GET", [], 204]])
    );
    assert_eq!(
        wire["put-continue"]["transactions"],
        json!([["PUT", [100, 103], 201], ["DELETE", [], 204]])
    );
    for (case, samples) in [("methods", 6), ("server-options", 2), ("put-continue", 1)] {
        let measured = &evidence["observations"][case];
        let times = measured["ttfb_ns"].as_array().unwrap();
        let bounds = measured["client_upper_ns"].as_array().unwrap();
        assert_eq!(times.len(), samples);
        assert_eq!(bounds.len(), samples);
        for (elapsed, bound) in times.iter().zip(bounds) {
            assert!(elapsed.as_u64().unwrap() <= bound.as_u64().unwrap());
        }
    }
    assert!(
        evidence["observations"]["put-continue"]["ttfb_ns"][0]
            .as_u64()
            .unwrap()
            >= 60_000_000
    );
    let errors = &added["timing-errors"];
    assert_eq!(errors["patch-early-final"]["outcome"], "unmatched_response");
    assert_eq!(
        errors["patch-early-final"]["transactions"],
        json!([["PATCH", [], null]])
    );
    for name in [
        "get-star",
        "bad-star",
        "method-prefix",
        "method-suffix",
        "method-case",
    ] {
        assert_eq!(errors[name], old);
    }
}

#[test]
fn http_close_delimited_evidence_requires_the_server_fin_in_both_modes() {
    let evidence = EOF.get();
    let report = &evidence["report"];
    assert_eq!(
        report_hash(report.clone()),
        evidence["checks"]["summary_sha256"]
    );
    let mut timing = TIMING.get()["report"].clone();
    timing["product"] = report["product"].clone();
    assert_eq!(
        report_hash(timing),
        evidence["checks"]["timing_summary_sha256"]
    );

    let mut connections = 0;
    for mode in ["sequence", "timing"] {
        let runs = &report["cases"][mode];
        for (name, group) in runs.as_object().unwrap() {
            let incomplete = !matches!(name.as_str(), "eof-caddy" | "eof-fin");
            assert_eq!(group["exit"], if incomplete { 3 } else { 0 });
            assert_eq!(group["incomplete"], incomplete);
            for check in ["zero_counters", "private_fields_absent", "detached"] {
                assert_eq!(group[check], true, "{mode}/{name}: {check}");
            }
            connections += group["cases"].as_object().unwrap().len();
        }
        let caddy = &runs["eof-caddy"]["cases"]["caddy"];
        assert_eq!(caddy["client_statuses"], json!([200, 502]));
        assert_eq!(caddy["statuses"], caddy["client_statuses"]);
        assert_eq!(caddy["outcome"], "close_delimited");

        let fin = &runs["eof-fin"]["cases"];
        let normal = &fin["normal"];
        assert_eq!(normal["statuses"], json!([204, 503]));
        assert_eq!(normal["outcome"], "close_delimited");
        for (group, case, outcome) in [
            ("eof-open", "client-fin-only", "awaiting_eof"),
            ("eof-reset", "reset", "reset_before_eof"),
        ] {
            let row = &runs[group]["cases"][case];
            assert_eq!(row["client_bytes"], normal["client_bytes"]);
            assert_eq!(row["outcome"], outcome);
            assert_eq!(row["statuses"], json!([204]));
            if mode == "timing" {
                assert_eq!(normal["pending_without_time"], 0);
                assert_eq!(row["pending_without_time"], 1);
            }
        }
        let partial = &runs["eof-partial"]["cases"];
        for case in ["cut-headers", "cut-length", "missing-zero"] {
            assert_eq!(partial[case]["outcome"], "partial_response");
            assert_eq!(partial[case]["statuses"], json!([]));
        }
        let header = fin["empty-body"]["client_bytes"].as_u64().unwrap();
        let limit = header + 16 * 1024 * 1024;
        assert_eq!(fin["at-limit"]["client_bytes"], limit);
        assert_eq!(fin["at-limit"]["statuses"], json!([200]));
        assert_eq!(partial["over-limit"]["client_bytes"], limit + 1);
        assert_eq!(partial["over-limit"]["outcome"], "limit_reached");
        assert_eq!(partial["over-limit"]["statuses"], json!([]));
    }
    assert_eq!(evidence["checks"]["connections_per_run"], connections);
    let pipeline = &report["cases"]["timing"]["eof-pipeline"]["cases"];
    assert_eq!(pipeline["head-first"]["statuses"], json!([200, 404]));
    assert_eq!(pipeline["pending"]["outcome"], "awaiting_final");
    assert_eq!(pipeline["pending"]["statuses"], json!([200]));
    assert_eq!(pipeline["pending"]["pending_without_time"], 1);
}

#[test]
fn http_timing_pairs_only_acknowledged_final_responses() {
    let evidence = TIMING.get();
    let report = &evidence["report"];
    assert_eq!(
        report_hash(report.clone()),
        evidence["checks"]["summary_sha256"]
    );
    let cases = &report["cases"];
    for name in ["timing-caddy", "timing-wire", "timing-errors"] {
        let group = &cases[name];
        assert_eq!(group["exit"], if name == "timing-errors" { 3 } else { 0 });
        assert_eq!(group["incomplete"], name == "timing-errors");
        for check in [
            "elapsed_bounds_checked",
            "private_fields_absent",
            "zero_counters",
            "detached",
        ] {
            assert_eq!(group[check], true, "{name}: {check}");
        }
    }
    let pipeline = &cases["timing-caddy"]["cases"]["pipeline"];
    assert_eq!(
        pipeline["client_statuses"],
        json!([200, 404, 503, 200, 404])
    );
    for (i, method) in ["GET", "HEAD", "POST", "HEAD", "GET"].iter().enumerate() {
        assert_eq!(
            pipeline["transactions"][i],
            json!([method, [], pipeline["client_statuses"][i]])
        );
    }
    let wire = &cases["timing-wire"]["cases"];
    assert_eq!(
        wire["continue"]["transactions"],
        json!([
            ["POST", [100, 103], 201],
            ["HEAD", [], 200],
            ["GET", [], 200]
        ])
    );
    assert_eq!(
        wire["chunked-upload"]["transactions"],
        json!([["POST", [], 204], ["GET", [], 204]])
    );
    let errors = &cases["timing-errors"]["cases"];
    assert_eq!(errors["early-final"]["outcome"], "unmatched_response");
    assert_eq!(
        errors["early-final"]["transactions"],
        json!([["POST", [], null]])
    );
    assert_eq!(
        errors["pending"]["transactions"][1],
        json!(["HEAD", [103], null])
    );
    assert_eq!(
        errors["truncated"]["transactions"][1],
        json!(["GET", [], null])
    );
    assert_eq!(errors["request-limit"]["outcome"], "limit_reached");
    assert_eq!(errors["interim-limit"]["transactions"][0][2], Value::Null);
    assert_eq!(
        errors["metadata-budget"]["outcome"],
        "segment_budget_exhausted"
    );
    assert_eq!(errors["fresh"]["transactions"], json!([["GET", [], 204]]));
}
