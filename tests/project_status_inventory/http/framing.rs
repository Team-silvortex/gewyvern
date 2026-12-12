use super::super::check_product_reports;
use super::{
    CHUNKED, EOF, METHODS, PENDING, SEQUENCE, STATUS_CI108, TIMING, check_extensions, report_hash,
};
use serde_json::{Value, json};

#[test]
fn http_package_reports_distinguish_prefixes_from_completed_exchanges() {
    let evidence = STATUS_CI108.get();
    check_product_reports(evidence);
    let runs = &evidence["report"]["common_cases"];
    for mode in ["caddy", "prefix", "incomplete"] {
        let run = &runs[mode];
        assert_eq!(run["exit"], if mode == "incomplete" { 3 } else { 0 });
        assert_eq!(run["incomplete"], mode == "incomplete");
        assert_eq!(run["private_fields_absent"], true);
        assert_eq!(run["zero_counters"], true);
        assert_eq!(run["detached"], true);
    }
    let real = &runs["caddy"]["cases"];
    assert_eq!(
        real["reuse-ok-first"]["client_statuses"],
        serde_json::json!([200, 503, 404])
    );
    assert_eq!(
        real["reuse-error-first"]["client_statuses"],
        serde_json::json!([503, 200])
    );
    for row in real.as_object().unwrap().values() {
        assert_eq!(row["status"], row["client_statuses"][0]);
    }
    let short = &runs["incomplete"]["cases"];
    let prefix = &runs["prefix"]["cases"];
    for (before, after, end) in [
        ("cut-before-space", "cut-after-prefix", "eof"),
        ("reset-before-space", "reset-after-prefix", "reset"),
    ] {
        assert_eq!(short[before]["close"], end);
        assert_eq!(short[before]["client_bytes"], 12);
        assert_eq!(short[before]["outcome"], "incomplete_prefix");
        assert_eq!(short[before].get("status"), Some(&Value::Null));
        assert_eq!(prefix[after]["close"], end);
        assert_eq!(prefix[after]["client_bytes"], 13);
        assert_eq!(prefix[after]["status"], 502);
    }
    assert_eq!(short["fresh-after-eof"]["status"], 201);
    assert_eq!(prefix["interim"]["status"], 103);
    assert_eq!(prefix["cut-in-body"]["status"], 200);
}

#[test]
fn workspace_http_sequences_keep_the_package_default_and_only_complete_frames() {
    let evidence = SEQUENCE.get();
    let previous = STATUS_CI108.get();
    let report = &evidence["report"];
    assert_eq!(
        evidence["checks"]["summary_sha256"],
        report_hash(report.clone())
    );
    assert_eq!(
        report["cases"]["default"],
        previous["report"]["common_cases"]
    );
    let runs = &report["cases"]["sequence"];
    for mode in [
        "caddy",
        "framing",
        "capacity",
        "prefix",
        "incomplete",
        "boundaries",
    ] {
        let run = &runs[mode];
        let partial = !matches!(mode, "caddy" | "framing");
        assert_eq!(run["exit"], if partial { 3 } else { 0 });
        assert_eq!(run["incomplete"], partial);
        for check in ["zero_counters", "private_fields_absent", "detached"] {
            assert_eq!(run[check], true, "{mode}: {check}");
        }
    }
    let real = &runs["caddy"]["cases"];
    for (key, client) in previous["report"]["common_cases"]["caddy"]["cases"]
        .as_object()
        .unwrap()
    {
        assert_eq!(real[key]["statuses"], client["client_statuses"]);
        assert_eq!(real[key]["statuses"], real[key]["client_statuses"]);
    }
    let split = &runs["framing"]["cases"]["split"];
    assert_eq!(split["confirmed_splits"], 5);
    assert_eq!(split["statuses"], serde_json::json!([200, 204]));
    let prefix = &runs["prefix"]["cases"];
    assert_eq!(prefix["interim"]["statuses"], serde_json::json!([103, 503]));
    assert_eq!(prefix["cut-in-body"]["statuses"], serde_json::json!([]));
    let limits = &runs["capacity"]["cases"];
    let full = &limits["overflow"];
    let received = full["client_statuses"].as_array().unwrap();
    assert_eq!(received.len(), 33);
    assert_eq!(full["outcome"], "limit_reached");
    assert_eq!(full["statuses"], serde_json::json!(received[..32]));
    assert_eq!(limits["exactly-32"]["outcome"], "framed");
    assert_eq!(
        limits["fresh-after-limit"]["statuses"],
        serde_json::json!([503, 200])
    );
    let boundaries = &runs["boundaries"]["cases"];
    assert_eq!(
        boundaries["short-second"]["statuses"],
        serde_json::json!([204])
    );
    assert_eq!(boundaries["only-interim"]["outcome"], "awaiting_final");
    assert_eq!(
        boundaries["split-transfer"]["outcome"],
        "unsupported_framing"
    );
    assert_eq!(boundaries["duplicate"]["outcome"], "malformed_frame");
}

#[test]
fn chunked_http_evidence_rebuilds_the_full_sequence_run() {
    let original = SEQUENCE.get();
    let evidence = CHUNKED.get();
    let mut report = original["report"].clone();
    assert_eq!(
        report_hash(report.clone()),
        evidence["baseline"]["summary_sha256"]
    );
    let delta = &evidence["report_delta"];
    report["product"] = delta["product"].clone();
    let runs = &mut report["cases"]["sequence"];
    let split = &mut runs["boundaries"]["cases"]["split-transfer"];
    assert_eq!(split["outcome"], "unsupported_framing");
    assert_eq!(
        split["client_bytes"],
        delta["split_transfer"]["client_bytes"]
    );
    *split = delta["split_transfer"].clone();
    assert_eq!(split["outcome"], "framed");
    assert_eq!(split["statuses"], json!([200]));
    for key in ["caddy-chunked", "chunked", "chunk-errors"] {
        assert!(runs.get(key).is_none());
        runs[key] = delta["added_sequence_groups"][key].clone();
        let group = &runs[key];
        assert_eq!(group["exit"], if key == "chunk-errors" { 3 } else { 0 });
        assert_eq!(group["incomplete"], key == "chunk-errors");
        for check in ["zero_counters", "private_fields_absent", "detached"] {
            assert_eq!(group[check], true, "{key}: {check}");
        }
    }
    let real = &runs["caddy-chunked"]["cases"];
    for case in real.as_object().unwrap().values() {
        assert_eq!(case["statuses"], case["client_statuses"]);
        assert_eq!(case["outcome"], "framed");
    }
    assert_eq!(real["streamed"]["client_data_chunks"], json!([2, 0]));
    assert_eq!(real["streamed"]["client_trailer_verified"], true);
    assert_eq!(real["streamed"]["statuses"], json!([203, 404]));
    let bytewise = &runs["chunked"]["cases"]["bytewise"];
    assert_eq!(
        bytewise["confirmed_splits"].as_u64().unwrap() + 1,
        bytewise["client_bytes"]
    );
    assert_eq!(bytewise["statuses"], json!([103, 200, 404]));
    let errors = &runs["chunk-errors"]["cases"];
    for case in [
        "size-cut",
        "body-cut",
        "no-zero",
        "trailer-cut",
        "final-lf-cut",
    ] {
        assert_eq!(errors[case]["outcome"], "partial_response");
    }
    assert_eq!(errors["final-lf-cut"]["statuses"], json!([204]));
    assert_eq!(errors["body-cut"]["close"], "reset");
    assert_eq!(errors["bad-separator"]["outcome"], "malformed_frame");
    assert_eq!(errors["oversize-total"]["outcome"], "limit_reached");
    assert_eq!(errors["coding-list"]["outcome"], "unsupported_framing");
    assert_eq!(errors["fresh-chunked"]["statuses"], json!([200]));
    // Reusing the unchanged groups pins the default mode and every prior
    // control without duplicating the previous Linux report in the repository.
    assert_eq!(
        report_hash(report.clone()),
        evidence["checks"]["summary_sha256"]
    );
    let timing = TIMING.get();
    report["product"] = timing["report"]["product"].clone();
    assert_eq!(
        report_hash(report.clone()),
        timing["checks"]["sequence_summary_sha256"]
    );
    let eof = EOF.get();
    report["product"] = eof["report"]["product"].clone();
    let control = &mut report["cases"]["sequence"]["boundaries"]["cases"]["close-delimited"];
    assert_eq!(control["outcome"], "unsupported_framing");
    assert_eq!(
        control["client_bytes"],
        eof["checks"]["sequence_control"]["client_bytes"]
    );
    *control = eof["checks"]["sequence_control"].clone();
    assert_eq!(control["outcome"], "close_delimited");
    assert_eq!(control["statuses"], json!([200]));
    assert_eq!(
        report_hash(report.clone()),
        eof["checks"]["sequence_summary_sha256"]
    );
    let methods = METHODS.get();
    report["product"] = methods["report_delta"]["product"].clone();
    assert_eq!(
        report_hash(report.clone()),
        methods["checks"]["sequence_summary_sha256"]
    );
    let pending = PENDING.get();
    report["product"] = pending["report_delta"]["product"].clone();
    assert_eq!(
        report_hash(report.clone()),
        pending["checks"]["sequence_summary_sha256"]
    );
    check_extensions("sequence", report);
}
