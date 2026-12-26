use super::*;
use gewyvern::evidence::postgres::MAX_REPORT_BYTES;

fn full_capture() -> Value {
    let mut input = fixture(BACKEND);
    let mut row = input["connections"][0].take();
    let events = row["events"].as_array().unwrap();
    row["events"] = Value::Array(events.iter().take(8).cycle().take(32).cloned().collect());
    row["server_payload_segments"] = json!(32);
    input["connections"] = Value::Array(
        (1..=64)
            .map(|i| {
                row["socket_cookie"] = json!(i.to_string());
                row["local_port"] = json!(50000 + i);
                row.clone()
            })
            .collect(),
    );
    input
}

fn full_trace() -> Value {
    let group = "parse bind execute close sync execute sync parse_complete bind_complete error E command_complete T execute sync command_complete T ";
    let mut input = trace(&format!("T {}", group.repeat(15)));
    input["connections"] = json!(vec![input["connections"][0].clone(); 64]);
    input
}

#[test]
fn full_windows_keep_exact_connection_local_recovery_counts() {
    let capture = read(&full_capture());
    assert_eq!(capture.totals.events, 2048);
    assert_eq!(capture.totals.failed_intervals, 256);
    assert_eq!(capture.totals.left_failed_state, 256);
    let report = read(&full_trace());
    assert_eq!(report.totals.events, 16384);
    assert_eq!(report.totals.errors, 960);
    assert_eq!(report.totals.left_failed_state, 960);
    let summary = report.exchange_summary.unwrap();
    assert_eq!(summary.syncs_with_ready, 2880);
    assert_eq!(summary.open_cycles, 0);
    assert_eq!(summary.inferred_skipped, 960);
    assert_eq!(summary.errors_with_sync_and_ready, 960);
}

#[test]
#[ignore = "explicit offline release measurement; no wall-clock CI threshold"]
fn saved_window_profile() {
    for (name, input, expected) in [
        ("backend", full_capture(), 2048),
        ("exchange", full_trace(), 16384),
    ] {
        let text = input.to_string();
        drop(input);
        assert!(text.len() as u64 <= MAX_REPORT_BYTES);
        assert_eq!(diagnose(&text).unwrap().totals.events, expected);
        let mut timings = [std::time::Duration::ZERO; 7];
        for time in &mut timings {
            let now = std::time::Instant::now();
            let report = diagnose(std::hint::black_box(&text)).unwrap();
            *time = now.elapsed();
            assert_eq!(report.totals.events, expected);
            assert_eq!(report.assessment, Assessment::Observed);
        }
        timings.sort_unstable();
        eprintln!(
            "PostgreSQL {name}: {} input bytes, {expected} events, median of 7: {:?}",
            text.len(),
            timings[3]
        );
    }
}

#[test]
fn limits_apply_before_diagnosis_and_never_truncate_to_a_good_prefix() {
    let mut v = fixture(BACKEND);
    let mut row = v["connections"][0].take();
    row["events"] = json!(vec![json!({"type":"ready","state":"I"}); 32]);
    v["connections"] = Value::Array(
        (1..=64)
            .map(|i| {
                row["socket_cookie"] = json!(i.to_string());
                row.clone()
            })
            .collect(),
    );
    assert_eq!(read(&v).totals.events, 2048);
    row["socket_cookie"] = json!("65");
    v["connections"].as_array_mut().unwrap().push(row);
    reject(&v);
    v["connections"].as_array_mut().unwrap().pop();
    v["connections"][63]["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"notification_response"}));
    reject(&v);
    let mut v = trace(&format!("I {}flush", "sync I ".repeat(127)));
    let row = v["connections"][0].clone();
    v["connections"] = json!(vec![row.clone(); 64]);
    let report = read(&v);
    assert_eq!(report.totals.events, 16384);
    assert_eq!(report.exchange_summary.unwrap().syncs_with_ready, 8128);
    v["connections"].as_array_mut().unwrap().push(row);
    reject(&v);
    v["connections"].as_array_mut().unwrap().pop();
    v["connections"][63]["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"sync"}));
    reject(&v);
    assert_eq!(
        diagnose(&" ".repeat(MAX_REPORT_BYTES as usize + 1)).unwrap_err(),
        InputError::TooLarge
    );
}

#[test]
fn reject_ambiguous_envelopes_and_fields_without_changing_evidence_source() {
    for (pointer, value) in [
        ("/kind", json!("postgres_v3_exchange_trace")),
        ("/schema_version", json!(2)),
        ("/scope", json!("ipv4_loopback_client_bidirectional")),
        ("/remote_tcp_port", json!(0)),
        ("/cgroup", json!("relative")),
        ("/connections/0/socket_cookie", json!("07")),
        ("/connections/0/local_port", json!(0)),
        ("/connections/0/server_payload_segments", json!(0)),
        ("/connections/0/outcome", json!("partial_frame")),
        ("/counters/invalid_packets", json!(1)),
        ("/incomplete", json!(true)),
    ] {
        let mut input = fixture(BACKEND);
        *input.pointer_mut(pointer).unwrap() = value;
        reject(&input);
    }
    for key in [
        "sql",
        "arguments",
        "statement_name",
        "portal",
        "message",
        "channel",
        "payload",
        "pid",
    ] {
        let mut input = fixture(EXTENDED);
        input["connections"][0]["events"][1][key] = json!("private");
        reject(&input);
    }
    let mut exchange = fixture(EXTENDED);
    exchange["connections"][0]["socket_cookie"] = json!("42");
    reject(&exchange);
    let mut exchange = fixture(EXTENDED);
    exchange["incomplete"] = json!(false);
    reject(&exchange);
    assert!(
        diagnose(&EXTENDED.replacen(
            "\"type\": \"parse\"",
            "\"type\":\"bind\",\"type\":\"parse\"",
            1
        ))
        .is_err()
    );
    let mut bad = fixture(BACKEND);
    bad["connections"][0]["events"] = json!([{"type":"ready","state":"I"},["parse"]]);
    reject(&bad);
}

#[test]
fn capture_loss_no_observations_and_actual_errors_have_distinct_outcomes() {
    let mut input = fixture(BACKEND);
    input["connections"] = json!([]);
    assert_eq!(read(&input).assessment, Assessment::NoObservations);
    input["incomplete"] = json!(true);
    input["counters"]["missing_cookie"] = json!(1);
    assert_eq!(read(&input).assessment, Assessment::Gaps);
    assert_eq!(read(&trace("")).assessment, Assessment::NoObservations);
    for fault in [
        "partial_frame",
        "conflicting",
        "sequence_discontinuity",
        "malformed_frame",
        "unsupported_type",
        "limit_reached",
        "segment_budget_exhausted",
        "read_failure",
        "invalid_map_record",
    ] {
        let mut v = fixture(GAPS);
        v["connections"][0]["outcome"] = json!(fault);
        assert_eq!(read(&v).assessment, Assessment::Gaps);
        v["connections"][0]["events"] = json!([{"type":"ready","state":"T"}]);
        reject(&v);
    }
}
