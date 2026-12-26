use super::*;

fn full_capture() -> Value {
    let mut v = fixture(BACKEND);
    let mut row = v["connections"][0].take();
    let sample = row["events"].take();
    let mut events = vec![sample[0].clone(), sample[1].clone()];
    for _ in 0..5 {
        for i in [2, 3, 4, 5, 6, 10] {
            events.push(sample[i].clone());
        }
    }
    row["events"] = Value::Array(events);
    row["server_payload_segments"] = json!(32);
    v["connections"] = Value::Array(
        (1..=64)
            .map(|i| {
                row["socket_cookie"] = json!(i.to_string());
                row["local_port"] = json!(50000 + i);
                row.clone()
            })
            .collect(),
    );
    v
}

fn full_trace() -> Value {
    let cycle = json!([
        {"type":"stmt_prepare"},{"type":"prepare_ok","statement_id":42,"parameters":0,"columns":0},
        {"type":"stmt_execute","statement_id":42},{"type":"result_start","columns":1},
        {"type":"column_def"},{"type":"binary_row"},{"type":"ok","status_flags":11},
        {"type":"result_start","columns":1},{"type":"column_def"},{"type":"ok","status_flags":10},
        {"type":"ok","status_flags":2},{"type":"stmt_execute","statement_id":42},
        {"type":"error","errno":1064,"sqlstate_bucket":"42000"},
        {"type":"stmt_reset","statement_id":42},{"type":"ok","status_flags":2},
        {"type":"stmt_close","statement_id":42}
    ]);
    let events = cycle
        .as_array()
        .unwrap()
        .iter()
        .cycle()
        .take(256)
        .cloned()
        .collect();
    let mut v = trace(true, Value::Array(events));
    v["connections"] = json!(vec![v["connections"][0].clone(); 64]);
    v
}

#[test]
fn maximum_windows_are_complete_and_oversize_is_not_silently_truncated() {
    for (mut v, n) in [(full_capture(), 2048), (full_trace(), 16384)] {
        let r = read(&v);
        assert_eq!(r.totals.events, n);
        assert_eq!(r.connections, 64);
        assert_eq!(r.assessment, Assessment::Observed);
        if let Some(s) = r.exchange_summary {
            assert_eq!(s.completed_prepares, 1024);
            assert_eq!(s.linked_executes, 2048);
            assert_eq!(s.multi_result_set_commands, 1024);
            assert_eq!(s.errors_with_next_status, 1024);
            assert_eq!(s.unmatched_statement_requests, 0);
            assert_eq!(r.totals.errors_with_later_success, 1024);
        } else {
            assert_eq!(r.totals.result_sets, 320);
            assert_eq!(r.totals.errors_with_later_success, 320);
        }
        let mut row = v["connections"][0].clone();
        if n == 2048 {
            row["socket_cookie"] = json!("65");
        }
        v["connections"].as_array_mut().unwrap().push(row);
        reject(&v);
        v["connections"].as_array_mut().unwrap().pop();
        let extra = if n == 2048 { "command_ok" } else { "query" };
        v["connections"][63]["events"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":extra}));
        reject(&v);
    }
    let mut exact = BACKEND.to_owned();
    exact.extend(std::iter::repeat_n(
        ' ',
        MAX_REPORT_BYTES as usize - exact.len(),
    ));
    assert_eq!(diagnose(&exact).unwrap().totals.events, 13);
    assert_eq!(diagnose(&(exact + " ")).unwrap_err(), InputError::TooLarge);
}

#[test]
fn empty_loss_and_unsupported_are_not_equivalent() {
    let mut v = fixture(BACKEND);
    v["connections"] = json!([]);
    assert_eq!(read(&v).assessment, Assessment::NoObservations);
    assert_eq!(
        read(&trace(true, json!([]))).assessment,
        Assessment::NoObservations
    );
    v["counters"]["missing_cookie"] = json!(1);
    v["incomplete"] = json!(true);
    let r = read(&v);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert!(r.gap_connection_indexes.is_empty());
    for fault in [
        "conflicting",
        "invalid_map_record",
        "sequence_discontinuity",
        "partial_frame",
        "unsupported_type",
        "malformed_frame",
        "limit_reached",
        "segment_budget_exhausted",
        "read_failure",
    ] {
        let mut input = fixture(GAPS);
        input["connections"][0]["outcome"] = json!(fault);
        assert_eq!(read(&input).gap_connection_indexes, [0, 1]);
        input["connections"][0]["events"] = json!([{"type":"greeting_v10"},{"type":"auth_ok"}]);
        reject(&input);
    }
}

#[test]
fn trace_inputs_have_a_closed_vocabulary_no_private_fields_and_no_ambiguous_shapes() {
    for (path, value) in [
        ("/kind", json!("mysql_classic_exchange_trace")),
        ("/scope", json!("ipv4_loopback_client_bidirectional")),
        ("/remote_tcp_port", json!(0)),
        ("/cgroup", json!("relative")),
        ("/connections/1/socket_cookie", json!("8170401")),
        ("/connections/0/socket_cookie", json!("01")),
        ("/connections/0/local_port", json!(0)),
        ("/connections/0/server_payload_segments", json!(0)),
        ("/connections/0/outcome", json!("unknown")),
        ("/counters/invalid_packets", json!(1)),
        ("/incomplete", json!(true)),
    ] {
        let mut v = fixture(BACKEND);
        *v.pointer_mut(path).unwrap() = value;
        reject(&v);
    }
    let good = trace(
        true,
        json!([{"type":"query"},{"type":"ok","status_flags":2}]),
    );
    for extra in [
        "query",
        "sql",
        "values",
        "payload",
        "user",
        "message",
        "statement_id",
        "status_flags",
    ] {
        let mut bad = good.clone();
        bad["connections"][0]["events"][0][extra] = json!("private");
        reject(&bad);
    }
    for bad in [
        json!({"type":"ok"}),
        json!({"type":"ok","status_flags":null}),
        json!({"type":"ok","status_flags":65536}),
        json!({"type":"ok","status_flags":64}),
        json!({"type":"ok","status_flags":128}),
        json!({"type":"ok","status_flags":4096}),
        json!({"type":"ok","status_flags":2,"more_results":false}),
        json!({"type":"error","errno":1054,"sqlstate_bucket":"42000","status_flags":2}),
        json!({"type":"error","errno":0,"sqlstate_bucket":"other"}),
        json!({"type":"error","errno":1,"sqlstate_bucket":"private"}),
        json!({"type":"error","errno":65536,"sqlstate_bucket":"other"}),
        json!({"type":"eof","status_flags":2}),
        json!({"type":0}),
        json!(["ok", 2]),
    ] {
        reject(&trace(true, json!([{"type":"query"},bad])));
    }
    for value in [
        json!(null),
        json!(-1),
        json!(4294967296u64),
        json!("private"),
    ] {
        reject(&trace(
            true,
            json!([{"type":"stmt_execute","statement_id":value}]),
        ));
    }
    let mut bad = good.clone();
    bad["connections"][0]["deprecate_eof"] = Value::Null;
    reject(&bad);
    let mut bad = good.clone();
    bad["connections"][0]["socket_cookie"] = json!("42");
    reject(&bad);
    let mut bad = good.clone();
    bad["incomplete"] = json!(false);
    reject(&bad);
    let mut bad = good;
    bad["schema_version"] = json!(2);
    reject(&bad);
    for bad in [
        PREPARED.replacen(
            "\"type\": \"stmt_prepare\"",
            "\"type\":\"query\",\"type\":\"stmt_prepare\"",
            1,
        ),
        PREPARED.replacen(
            "\"statement_id\":",
            "\"statement_id\":1,\"statement_id\":",
            1,
        ),
        BACKEND.replacen(
            "\"value_bytes\": null",
            "\"value_bytes\": 1, \"value_bytes\": null",
            1,
        ),
    ] {
        assert!(diagnose(&bad).is_err());
    }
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
            "MySQL {name}: {} input bytes, {expected} events, median of 7: {:?}",
            text.len(),
            timings[3]
        );
    }
}
