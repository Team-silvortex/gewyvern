use super::*;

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
