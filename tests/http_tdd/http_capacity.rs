use super::*;
use gewyvern::evidence::http::diagnose_with_client_completed;

fn compare(input: &Value, client: u64) -> Value {
    json!(diagnose_with_client_completed(&input.to_string(), client).unwrap())
}

fn full_window(mixed: bool) -> Value {
    let mut v = raw(TIMING);
    let methods = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
    let rows = (0..64).map(|i| {
        let txs = (0..8).map(|j| {
            let n = 8 * i + j;
            json!({
                "method": if mixed {methods[n % methods.len()]} else {"GET"},
                "interim_statuses":[], "status":if mixed {200 + n % 400} else {200},
                "reuse_idle_ns":null, "request_headers_ns":0, "request_body_ns":0,
                "final_ttfb_ns":n+1,"response_headers_ns":0,"response_body_ns":0
            })
        }).collect::<Vec<_>>();
        json!({"socket_cookie":(1+i).to_string(),"local_port":51000+i,"outcome":"framed","transactions":txs})
    }).collect::<Vec<_>>();
    v["connections"] = Value::Array(rows);
    v["timing_summary"] = timing::summarize(&v);
    v
}

#[test]
fn full_window_distinguishes_a_withheld_socket_from_eight_pending_requests() {
    let mut input = full_window(false);
    let before = read(&input);
    assert_eq!(before["assessment"], "observed");
    assert!(before.get("completion_check").is_none());
    assert_eq!(compare(&input, 512)["assessment"], "observed");
    let metric = &before["timing_summary"]["metrics"]["total_ns"];
    assert_eq!(metric["samples"], 512);
    assert_eq!(metric["p50_ns"], 256);
    assert_eq!(metric["p95_ns"], 487);
    assert_eq!(metric["p99_ns"], 507);
    assert_eq!(metric["slowest"]["connection_index"], 63);
    assert_eq!(metric["slowest"]["transaction_index"], 7);

    input["incomplete"] = json!(true);
    let mut withheld = input.clone();
    withheld["connections"][63] = json!({
        "socket_cookie":"64","local_port":51063,"outcome":"sequence_discontinuity",
        "transactions":[],"sequence_context":{"server":{"delta_from_expected":-7,
        "payload_octets":7,"tcp_flags":24,"previous_close_flags":1}}
    });
    let partial = read(&withheld);
    assert_eq!(partial["withheld_connection_indexes"], json!([63]));
    let s = &partial["timing_summary"];
    assert_eq!(s["completed_requests"], 504);
    assert_eq!(s["pending_requests"], 0);
    assert_eq!(s["coverage"]["connections_without_samples"], 1);
    assert_eq!(s["coverage"]["by_outcome"]["sequence_discontinuity"], 1);
    assert_eq!(
        partial["observations"][63]["sequence_context"]["server"]["delta_from_expected"],
        -7
    );
    let tail = &mut input["connections"][63];
    tail["outcome"] = json!("awaiting_final");
    for tx in tail["transactions"].as_array_mut().unwrap() {
        for field in [
            "status",
            "final_ttfb_ns",
            "response_headers_ns",
            "response_body_ns",
        ] {
            tx[field] = Value::Null;
        }
    }
    let waiting = read(&input);
    assert!(waiting.get("withheld_connection_indexes").is_none());
    let other = &waiting["timing_summary"];
    assert_eq!(s["metrics"], other["metrics"]);
    assert_eq!(other["completed_requests"], 504);
    assert_eq!(other["pending_requests"], 8);
    assert_eq!(other["coverage"]["by_outcome"]["awaiting_final"], 1);
    assert!(
        waiting["summary_check"]["differing_fields"]
            .as_array()
            .unwrap()
            .contains(&json!("timing_summary.pending_requests"))
    );
    assert!(
        !partial["summary_check"]["differing_fields"]
            .as_array()
            .unwrap()
            .contains(&json!("timing_summary.pending_requests"))
    );
    assert_eq!(waiting["assessment"], "gaps");
    assert_eq!(partial["assessment"], "gaps");

    // The same arithmetic discrepancy is possible with different evidence.
    // Neither an old summary nor a client total fills in a missing transaction.
    for (source, baseline) in [(&withheld, &partial), (&input, &waiting)] {
        let mut result = compare(source, 512);
        assert_eq!(
            result
                .as_object_mut()
                .unwrap()
                .remove("completion_check")
                .unwrap(),
            json!({
                "client_completed":512, "observed_completed":504,
                "absolute_difference":8, "relation":"client_higher"
            })
        );
        assert_eq!(&result, baseline);
        assert_eq!(compare(source, 504)["assessment"], "gaps");
    }
}

#[test]
fn completion_counts_are_independent_of_retention_counters_and_saved_claims() {
    let mut input = raw(ROLLING);
    let row = &mut input["connections"][0];
    row["first_transaction_index"] = json!(u32::MAX);
    let mut other = row.clone();
    other["socket_cookie"] = json!("2");
    other["local_port"] = json!(50742);
    input["connections"].as_array_mut().unwrap().push(other);
    input["completion_check"] = json!({"relation":"equal","observed_completed":0});
    input["withheld_connection_indexes"] = json!([0]);
    assert!(read(&input).get("completion_check").is_none());

    let observed = 2 * (u64::from(u32::MAX) + 1);
    let report = compare(&input, observed);
    assert_eq!(report["completion_check"]["relation"], "equal");
    assert_eq!(report["completion_check"]["observed_completed"], observed);
    assert_eq!(report["timing_summary"]["completed_requests"], 2);
    assert_eq!(report["timing_summary"]["pending_requests"], 2);
    assert_eq!(report["timing_summary"]["unfinished_uploads"], 2);
    assert!(report.get("withheld_connection_indexes").is_none());
    assert_eq!(report["assessment"], "gaps");

    let mut clean = raw(TIMING);
    clean["counters"]["admission_failures"] = json!(8);
    clean["incomplete"] = json!(true);
    let counter_only = compare(&clean, 4);
    assert_eq!(counter_only["assessment"], "gaps");
    assert_eq!(counter_only["completion_check"]["absolute_difference"], 0);
    assert_eq!(counter_only["gap_connection_indexes"], json!([]));
    assert!(counter_only.get("withheld_connection_indexes").is_none());
}

#[test]
fn only_timing_reports_support_independent_client_totals() {
    for input in [PREFIX, SEQUENCE] {
        assert_eq!(
            diagnose_with_client_completed(input, 2).unwrap_err(),
            InputError::TimingRequired
        );
    }
    let mut input = raw(TIMING);
    input["connections"] = json!([]);
    assert_eq!(compare(&input, 0)["assessment"], "no_observations");
    let report = compare(&input, u64::MAX);
    assert_eq!(report["assessment"], "gaps");
    assert_eq!(report["incomplete"], false);
    assert_eq!(report["completion_check"]["absolute_difference"], u64::MAX);
    assert!(report["timing_summary"]["metrics"]["total_ns"]["p95_ns"].is_null());
}

#[test]
fn full_grouped_capture_fits_and_all_statuses_remain_separate() {
    let text = full_window(true).to_string();
    assert!(text.len() as u64 <= MAX_REPORT_BYTES);
    let report = diagnose(&text).unwrap();
    assert_eq!(report.connections, 64);
    assert_eq!(report.final_responses, 512);
    assert_eq!(report.by_status.len(), 400);
    assert_eq!(report.by_status[&200], 2);
    assert_eq!(report.by_status[&599], 1);
    let summary = report.timing_summary.as_ref().unwrap();
    assert_eq!(summary["by_method"].as_object().unwrap().len(), 7);
    assert_eq!(summary["by_status"]["200"]["completed_requests"], 2);
    assert_eq!(summary["by_status_class"]["5xx"]["completed_requests"], 100);
    assert!(report.summary_check.unwrap().differing_fields.is_empty());
}

#[test]
#[ignore = "explicit release measurement; no wall-clock CI threshold"]
fn grouped_window_profile() {
    for mixed in [false, true] {
        let text = full_window(mixed).to_string();
        let mut samples = Vec::new();
        for _ in 0..8 {
            let started = std::time::Instant::now();
            let result = diagnose(std::hint::black_box(&text)).unwrap();
            let elapsed = started.elapsed();
            assert_eq!(result.final_responses, 512);
            samples.push(elapsed);
        }
        samples[1..].sort_unstable();
        eprintln!(
            "HTTP saved window: mixed={mixed} bytes={} 64 sockets 512 completions median of 7: {:?}",
            text.len(),
            samples[4]
        );
    }
}
