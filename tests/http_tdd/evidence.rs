use gewyvern::evidence::http::{InputError, MAX_REPORT_BYTES, diagnose};
use gewyvern::http::timing;
use serde_json::{Value, json};

#[path = "http_capacity.rs"]
mod capacity;
#[path = "http_invalid.rs"]
mod invalid;
#[path = "http_summary.rs"]
mod summary;

const PREFIX: &str = include_str!("../../docs/fixtures/http-evidence-prefix-synthetic.json");
const SEQUENCE: &str = include_str!("../../docs/fixtures/http-evidence-sequence-synthetic.json");
const TIMING: &str = include_str!("../../docs/fixtures/http-evidence-timing-synthetic.json");
const ROLLING: &str = include_str!("../../docs/fixtures/http-evidence-rolling-synthetic.json");

fn raw(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

fn read(v: &Value) -> Value {
    serde_json::to_value(diagnose(&v.to_string()).unwrap()).unwrap()
}

fn reject(v: &Value) {
    assert!(diagnose(&v.to_string()).is_err(), "should reject {v}");
}

fn reject_edits(input: &Value, cases: &[(&str, Value)]) {
    for (path, replacement) in cases {
        let mut v = input.clone();
        *v.pointer_mut(path).unwrap() = replacement.clone();
        reject(&v);
    }
}

fn connection(outcome: &str, transactions: Value) -> Value {
    json!({"socket_cookie":"99990001","local_port":56789,"outcome":outcome,
        "transactions":transactions})
}

fn with_rows(rows: Value) -> Value {
    let mut v = raw(TIMING);
    v["incomplete"] = json!(true);
    v["connections"] = rows;
    v
}

fn pending() -> Value {
    raw(ROLLING)["connections"][0]["transactions"][1].take()
}

#[test]
fn first_status_is_not_a_framed_response_or_a_latency_sample() {
    let mut input = raw(PREFIX);
    let report = read(&input);
    assert_eq!(report["kind"], "http_evidence");
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["source_kind"], input["kind"]);
    assert_eq!(report["assessment"], "observed");
    assert_eq!(report["verified_prefixes"], 2);
    assert_eq!(report["by_status"], json!({"103":1,"503":1}));
    assert_eq!(report["interim_responses"], 0);
    assert_eq!(report["final_responses"], 0);
    assert_eq!(report["by_outcome"]["not_http11"], 1);
    assert!(report.get("timing_summary").is_none());
    input["connections"][0]["status"] = json!(101);
    assert_eq!(read(&input)["by_status"]["101"], 1);
    input["connections"] = json!([input["connections"][2]]);
    assert_eq!(read(&input)["assessment"], "no_observations");
    input["connections"][0]["outcome"] = json!("incomplete_prefix");
    input["incomplete"] = json!(true);
    assert_eq!(read(&input)["assessment"], "gaps");
    input["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("status");
    reject(&input);
}

#[test]
fn sequence_keeps_verified_frames_without_inventing_requests_or_remaining_body_length() {
    let mut input = raw(SEQUENCE);
    let report = read(&input);
    assert_eq!(report["assessment"], "gaps");
    assert_eq!(report["verified_prefixes"], 0);
    assert_eq!(report["interim_responses"], 2);
    assert_eq!(report["final_responses"], 4);
    assert_eq!(report["gap_connection_indexes"], json!([2]));
    assert_eq!(report["observations"][2]["statuses"], json!([100, 201]));
    assert_eq!(
        report["observations"][2]["body_progress"]["chunk_remaining_bytes"],
        4
    );
    assert!(
        report["observations"][2]["body_progress"]
            .get("remaining_bytes")
            .is_none()
    );
    assert!(report.get("timing_summary").is_none());
    let row = &mut input["connections"][2];
    row.as_object_mut().unwrap().remove("body_progress");
    row["statuses"] = json!([100, 201, 103]);
    row["outcome"] = json!("awaiting_final");
    assert_eq!(read(&input)["interim_responses"], 3);
    input["connections"][2]["statuses"] = json!([100, 201, 103, 503]);
    reject(&input);
    input["connections"][2]["outcome"] = json!("framed");
    input["incomplete"] = json!(false);
    let report = read(&input);
    assert_eq!(report["assessment"], "observed");
    assert_eq!(report["by_status"]["503"], 2);
}

#[test]
fn retained_samples_match_capture_metrics_including_grouped_tail_attribution() {
    for fixture in [TIMING, ROLLING] {
        let input = raw(fixture);
        let mut live = timing::summarize(&input);
        let saved = read(&input);
        // All groups, including per-method/per-status intersections, must be
        // identical except for the deliberate change of locator.
        fn remap(v: &mut Value, input: &Value) {
            let Some(obj) = v.as_object_mut() else {
                return;
            };
            if let Some(cookie) = obj.remove("socket_cookie") {
                let (index, row) = input["connections"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .find(|(_, row)| row["socket_cookie"] == cookie)
                    .unwrap();
                obj.insert("connection_index".into(), json!(index));
                let absolute = row["first_transaction_index"].as_u64().unwrap_or(0)
                    + obj["transaction_index"].as_u64().unwrap();
                obj.insert("socket_transaction_index".into(), json!(absolute));
            }
            for value in obj.values_mut() {
                remap(value, input);
            }
        }
        remap(&mut live, &input);
        assert_eq!(saved["timing_summary"], live);
    }
    let report = read(&raw(TIMING));
    let s = &report["timing_summary"];
    assert_eq!(report["assessment"], "observed");
    assert_eq!(report["interim_responses"], 2);
    assert_eq!(report["final_responses"], 4);
    assert_eq!(s["completed_requests"], 4);
    assert_eq!(
        s["metrics"]["total_ns"],
        json!({"samples":4,
        "p50_ns":9_000_000,"p95_ns":75_000_000,"p99_ns":75_000_000,
        "slowest":{"method":"GET","status":503,"connection_index":0,"transaction_index":1,
        "socket_transaction_index":1,"duration_ns":75_000_000}})
    );
    assert_eq!(s["metrics"]["reuse_idle_ns"]["samples"], 1);
    assert_eq!(s["metrics"]["reuse_idle_ns"]["p99_ns"], 200_000_000);
    assert_eq!(s["by_method"]["POST"]["completed_requests"], 1);
    assert_eq!(
        s["by_method"]["GET"]["by_status_class"]["5xx"]["completed_requests"],
        1
    );
    assert_eq!(
        s["phase_attribution"]["inference"]["p95_tail_phase"],
        "final_ttfb_ns"
    );
    assert_eq!(s["phase_attribution"]["observed"]["p95_tail"]["samples"], 1);
}

#[test]
fn rolling_recomputes_only_retained_samples_and_exposes_overlapping_open_phases() {
    let mut input = raw(ROLLING);
    let report = read(&input);
    input["timing_summary"] = json!({"opaque":"private-data"});
    input["lifetime_summary"] = json!({"opaque":"private-data"});
    let without_claims = read(&input);
    assert!(without_claims.get("summary_check").is_none());
    assert_eq!(without_claims["timing_summary"], report["timing_summary"]);
    assert_eq!(
        report["summary_check"]["differing_fields"],
        json!([
            "timing_summary.completed_requests",
            "timing_summary.metrics.total_ns.p95_ns",
            "lifetime_summary.completed_requests"
        ])
    );
    assert_eq!(report["assessment"], "gaps");
    let s = &report["timing_summary"];
    assert_eq!(s["completed_requests"], 1);
    assert_eq!(s["pending_requests"], 1);
    assert_eq!(s["unfinished_uploads"], 1);
    assert_eq!(
        s["rolling_window"],
        json!({"sample_scope":"retained_transactions",
        "retired_completed_requests":17,"observed_completed_requests":18})
    );
    assert_eq!(s["metrics"]["total_ns"]["p95_ns"], 9_000_000);
    assert_eq!(
        s["metrics"]["total_ns"]["slowest"]["socket_transaction_index"],
        17
    );
    let row = &report["observations"][0];
    assert_eq!(
        row["open_state"],
        json!({"phases":["response_body","upload"],"quiet_ns":50_000_000})
    );
    assert_eq!(row["pending_signal"], "open_at_stop");
    assert_eq!(row["body_progress"]["remaining_bytes"], 8);
    assert_eq!(row["upload_progress"]["chunk_remaining_bytes"], 5);
    assert_eq!(row["transactions"][1]["status"], Value::Null);
    assert!(report.get("lifetime_summary").is_none());
}

#[test]
fn conflicting_claims_are_distinct_from_capture_loss_and_observations_are_retained() {
    let mut raw_timing = raw(TIMING);
    let summary = timing::summarize(&raw_timing);
    raw_timing["timing_summary"] = summary;
    let matching = read(&raw_timing);
    assert_eq!(matching["assessment"], "observed");
    assert_eq!(
        matching["summary_check"]["checked_fields"]
            .as_array()
            .unwrap()
            .len(),
        13
    );
    assert_eq!(matching["summary_check"]["differing_fields"], json!([]));
    raw_timing["timing_summary"]["metrics"]["total_ns"]["p99_ns"] = Value::Null;
    raw_timing["timing_summary"]["pending_requests"] = json!(23);
    raw_timing["timing_summary"]["coverage"]["incomplete"] = json!(true);
    raw_timing["timing_summary"]["coverage"]["connections_with_samples"] = Value::Null;
    let disagree = read(&raw_timing);
    assert_eq!(disagree["assessment"], "gaps");
    assert_eq!(disagree["incomplete"], false);
    assert_eq!(disagree["gap_connection_indexes"], json!([]));
    assert_eq!(disagree["timing_summary"], matching["timing_summary"]);
    assert_eq!(
        disagree["summary_check"]["differing_fields"],
        json!([
            "timing_summary.pending_requests",
            "timing_summary.metrics.total_ns.p99_ns",
            "timing_summary.coverage.incomplete",
            "timing_summary.coverage.connections_with_samples"
        ])
    );
    let mut rolling = raw(ROLLING);
    rolling["timing_summary"] = timing::summarize(&rolling);
    rolling["lifetime_summary"] = json!({"completed_requests":18});
    let r = read(&rolling);
    assert_eq!(
        r["summary_check"]["checked_fields"]
            .as_array()
            .unwrap()
            .len(),
        16
    );
    assert_eq!(r["summary_check"]["differing_fields"], json!([]));
    assert_eq!(r["assessment"], "gaps"); // Matching metadata cannot cure capture gaps.
    rolling["timing_summary"]["rolling_window"]["retired_completed_requests"] = json!(0);
    assert_eq!(
        read(&rolling)["summary_check"]["differing_fields"],
        json!(["timing_summary.rolling_window.retired_completed_requests"])
    );
}

#[test]
fn ties_use_numeric_cookie_not_connection_order_without_disclosing_the_cookie() {
    let mut v = raw(TIMING);
    let mut row = v["connections"][1].take();
    row["socket_cookie"] = json!("10");
    v["connections"] = json!([row, row]);
    v["connections"][1]["socket_cookie"] = json!("2");
    let out = read(&v);
    let summary = &out["timing_summary"];
    assert_eq!(
        summary["metrics"]["total_ns"]["slowest"]["connection_index"],
        1
    );
    assert_eq!(
        summary["phase_attribution"]["observed"]["p95_tail"]["samples"],
        2
    );
    assert_eq!(
        summary["phase_attribution"]["inference"]["p95_tail_phase"],
        Value::Null
    );
    for tx in v["connections"].as_array_mut().unwrap() {
        for name in [
            "request_headers_ns",
            "final_ttfb_ns",
            "response_headers_ns",
            "response_body_ns",
        ] {
            tx["transactions"][0][name] = json!(0);
        }
    }
    let total = &read(&v)["timing_summary"]["metrics"]["total_ns"];
    assert_eq!(total["p99_ns"], 0);
    assert_eq!(total["samples"], 2);
}

#[test]
fn empty_and_withheld_evidence_are_distinct_and_neither_implies_zero_latency() {
    let mut v = raw(TIMING);
    v["connections"] = json!([]);
    let empty = read(&v);
    assert_eq!(empty["assessment"], "no_observations");
    assert!(empty["timing_summary"]["metrics"]["total_ns"]["p95_ns"].is_null());
    v["timing_summary"] = timing::summarize(&v);
    assert_eq!(read(&v)["assessment"], "no_observations");
    v["timing_summary"]["metrics"]["total_ns"]["p95_ns"] = json!(0);
    assert_eq!(read(&v)["assessment"], "gaps");
    v.as_object_mut().unwrap().remove("timing_summary");
    for name in [
        "admission_failures",
        "missing_cookie",
        "unanchored_payload_packets",
        "invalid_packets",
    ] {
        v["counters"][name] = json!(1);
        reject(&v);
        v["incomplete"] = json!(true);
        let lost = read(&v);
        assert_eq!(lost["assessment"], "gaps");
        assert_eq!(lost["gap_connection_indexes"], json!([]));
        v["incomplete"] = json!(false);
        v["counters"][name] = json!(0);
    }
    for outcome in [
        "conflicting",
        "sequence_discontinuity",
        "invalid_map_record",
        "missing_direction",
        "no_request",
    ] {
        let mut v = with_rows(json!([connection(outcome, json!([]))]));
        let r = read(&v);
        assert_eq!(r["assessment"], "gaps");
        if outcome == "no_request" {
            assert!(r.get("withheld_connection_indexes").is_none());
        } else {
            assert_eq!(r["withheld_connection_indexes"], json!([0]));
        }
        assert_eq!(r["timing_summary"]["pending_requests"], 0);
        assert_eq!(r["timing_summary"]["completed_requests"], 0);
        v["connections"][0]["transactions"] = raw(TIMING)["connections"][1]["transactions"].take();
        reject(&v);
    }
}

#[test]
fn upload_interims_pending_and_early_headers_do_not_release_final_timers() {
    let mut v = raw(ROLLING);
    let row = &mut v["connections"][0];
    row["transactions"] = json!([]);
    row["upload_progress"]["interim_statuses"] = json!([100, 103]);
    row["open_state"]["phases"] = json!(["upload"]);
    row.as_object_mut().unwrap().remove("body_progress");
    let r = read(&v);
    assert_eq!(r["interim_responses"], 2);
    assert_eq!(r["final_responses"], 0);
    assert_eq!(r["timing_summary"]["unfinished_uploads"], 1);
    assert_eq!(r["timing_summary"]["pending_requests"], 0);
    assert!(r["timing_summary"]["metrics"]["final_ttfb_ns"]["slowest"].is_null());
    let row = &mut v["connections"][0];
    row["outcome"] = json!("unmatched_response");
    row["pending_signal"] = json!("early_error_headers");
    row.as_object_mut().unwrap().remove("open_state");
    assert_eq!(read(&v)["final_responses"], 0);
    let mut tx = pending();
    tx["reuse_idle_ns"] = Value::Null;
    let mut v = with_rows(json!([connection("awaiting_final", json!([tx]))]));
    v["connections"][0]["pending_signal"] = json!("client_fin_only");
    let r = read(&v);
    assert_eq!(r["timing_summary"]["pending_requests"], 1);
    assert_eq!(r["by_status"], json!({"103":1}));
    assert!(r["timing_summary"]["metrics"]["total_ns"]["p50_ns"].is_null());
}

#[test]
fn a_staged_eof_body_is_not_a_final_even_if_earlier_requests_finished() {
    let mut txs = raw(TIMING)["connections"][1]["transactions"].take();
    txs.as_array_mut().unwrap().push(pending());
    for (outcome, signal) in [
        ("awaiting_eof", "open_at_stop"),
        ("reset_before_eof", "server_reset"),
    ] {
        let mut v = with_rows(json!([connection(outcome, txs.clone())]));
        v["connections"][0]["pending_signal"] = json!(signal);
        v["connections"][0]["body_progress"] = json!({"framing":"close_delimited",
            "phase":"awaiting_fin","observed_bytes":41});
        let r = read(&v);
        assert_eq!(r["final_responses"], 1);
        assert_eq!(r["timing_summary"]["pending_requests"], 1);
        assert_eq!(r["timing_summary"]["metrics"]["total_ns"]["samples"], 1);
        v["connections"][0]["body_progress"]["remaining_bytes"] = json!(42);
        reject(&v);
    }
}
