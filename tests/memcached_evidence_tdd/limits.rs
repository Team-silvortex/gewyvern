use super::*;

fn full_capture() -> Value {
    let mut v = fixture(BACKEND);
    let mut row = v["connections"][0].take();
    row["server_payload_segments"] = json!(32);
    row["max_replies_per_segment"] = json!(1);
    row["events"] = json!(vec![
        json!({
            "operation":"getq","status":0,"result":"hit","value_bytes":16777212
        });
        32
    ]);
    v["connections"] = Value::Array(
        (1..=64)
            .map(|i| {
                row["socket_cookie"] = json!(i.to_string());
                row.clone()
            })
            .collect(),
    );
    v
}

fn full_trace() -> Value {
    let mut events = Vec::new();
    for i in 0..128 {
        events.push(json!({"type":"request","operation":"getq","tag":i}));
    }
    for i in (0..128).rev() {
        events.push(json!({"type":"reply","operation":"getq","tag":i,"status":0,"value_bytes":i}));
    }
    let mut v = trace(Value::Array(events));
    v["connections"] = json!(vec![v["connections"][0].clone(); 64]);
    v
}

#[test]
fn exact_limits_and_overflow_at_the_last_record() {
    for (mut v, n) in [(full_capture(), 2048), (full_trace(), 8192)] {
        let r = read(&v);
        assert_eq!(r.assessment, Assessment::Observed);
        assert_eq!(r.totals.replies, n);
        if let Some(s) = r.exchange_summary {
            assert_eq!((s.paired_replies, s.max_consecutive_requests), (8192, 128));
            assert_eq!(r.observations[63].replies[127].request_index, Some(0));
        } else {
            assert_eq!(r.totals.hit_value_bytes, 2048 * 16777212u64);
        }
        let mut row = v["connections"][0].clone();
        if n == 2048 {
            row["socket_cookie"] = json!("65");
        }
        v["connections"].as_array_mut().unwrap().push(row);
        reject(&v);
        v["connections"].as_array_mut().unwrap().pop();
        let extra = v["connections"][63]["events"][0].clone();
        v["connections"][63]["events"]
            .as_array_mut()
            .unwrap()
            .push(extra);
        reject(&v);
    }
    let mut exact = BACKEND.to_owned();
    exact.extend(std::iter::repeat_n(
        ' ',
        MAX_REPORT_BYTES as usize - exact.len(),
    ));
    assert!(diagnose(&exact).is_ok());
    assert_eq!(diagnose(&(exact + " ")).unwrap_err(), InputError::TooLarge);
}

#[test]
fn malformed_shapes_unknown_fields_and_forged_labels_are_not_observations() {
    for (ptr, bad) in [
        ("/schema_version", json!(2)),
        ("/kind", json!("redis_resp2")),
        ("/scope", json!("ipv4_loopback_client_bidirectional")),
        ("/remote_tcp_port", json!(0)),
        ("/cgroup", json!("relative")),
        ("/incomplete", json!(true)),
        ("/connections/1/socket_cookie", json!("8170401")),
        ("/connections/0/socket_cookie", json!("01")),
        ("/connections/0/local_port", json!(0)),
        ("/connections/0/outcome", json!("partial_frame")),
        ("/connections/0/server_payload_segments", json!(0)),
        ("/connections/0/max_replies_per_segment", json!(5)),
        ("/connections/0/max_replies_per_segment", json!(13)),
        ("/connections/1/max_replies_per_segment", json!(1)),
        ("/connections/0/events/0/value_bytes", Value::Null),
        ("/connections/0/events/0/value_bytes", json!(16777213)),
        ("/connections/0/events/0/operation", json!("getkq")),
        ("/connections/0/events/0/operation", json!({"getq":null})),
        ("/connections/0/events/1/result", json!("stored")),
        ("/connections/0/events/2/result", json!("miss")),
        ("/connections/0/events/3/key_bytes", json!(0)),
        ("/connections/0/events/3/key_bytes", json!(251)),
        ("/connections/0/events/3/value_bytes", json!(16777210)),
        ("/connections/0/events/4/status", json!(0)),
        ("/connections/0/events/5/operation", json!("verbosity")),
        ("/connections/0/events/6/entries", json!(4097)),
        ("/connections/0/events/7/status", json!(65536)),
        ("/connections/0/events/9", json!(["version", 0, "ok"])),
        ("/counters", json!([0, 0, 0, 0])),
    ] {
        let mut v = fixture(BACKEND);
        *v.pointer_mut(ptr).unwrap() = bad;
        reject(&v);
    }
    for (i, field) in [
        (0, "key_bytes"),
        (2, "value_bytes"),
        (3, "key"),
        (4, "value_bytes"),
        (5, "opaque"),
        (6, "value_bytes"),
        (7, "message"),
        (8, "entries"),
        (9, "cas"),
    ] {
        let mut v = fixture(BACKEND);
        v["connections"][0]["events"][i][field] = json!(0);
        reject(&v);
    }
    for field in ["value_bytes", "result", "status"] {
        let mut v = fixture(BACKEND);
        v["connections"][0]["events"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        reject(&v);
    }
    let mut v = fixture(BACKEND);
    v["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("max_replies_per_segment");
    reject(&v);
    assert!(diagnose(&BACKEND.replacen("\"status\":0", "\"status\":0,\"status\":0", 1)).is_err());
}

#[test]
fn stat_frame_peak_is_not_the_number_of_exported_events() {
    let mut v = fixture(BACKEND);
    let row = &mut v["connections"][0];
    row["events"] = json!([{"operation":"stat","status":0,"result":"complete","entries":4096}]);
    row["max_replies_per_segment"] = json!(64);
    row["server_payload_segments"] = json!(65);
    assert_eq!(read(&v).totals.stat_entries, 4096);
    v["connections"][0]["server_payload_segments"] = json!(64);
    reject(&v);
    v["connections"][0]["events"] = json!([{"operation":"stat","status":1,"result":"not_found"}]);
    assert_eq!(read(&v).totals.errors, 1);
    v["connections"][0]["max_replies_per_segment"] = json!(257);
    reject(&v);
}

#[test]
fn strict_client_tags_and_coverage_are_not_interchangeable() {
    for event in [
        json!({"type":"get","operation":"get","tag":0}),
        json!({"type":0,"operation":"noop","tag":0}),
        json!({"type":{"request":null},"operation":"noop","tag":0}),
        json!({"type":"request","operation":{"noop":null},"tag":0}),
        json!({"type":"request","operation":"noop","tag":0,"status":null}),
        json!({"type":"request","operation":"get","tag":0,"value_bytes":0}),
        json!({"type":"request","operation":"getk","tag":0,"key_bytes":1}),
        json!({"type":"request","operation":"stat","tag":0,"entries":0}),
        json!({"type":"request","operation":"noop","tag":0,"status":0}),
        json!({"type":"request","operation":"noop","tag":4294967296u64}),
        json!({"type":"request","operation":"setq","tag":0,"key":"private"}),
        json!({"type":"reply","operation":"noop","tag":0}),
        json!({"type":"reply","operation":"noop","tag":0,"status":null}),
        json!({"type":"reply","operation":"noop","tag":0,"status":0,"value_bytes":null}),
        json!({"type":"reply","operation":"get","tag":1,"status":0}),
        json!({"type":"reply","operation":"getq","tag":1,"status":1,"value_bytes":0}),
        json!({"type":"reply","operation":"getkq","tag":1,"status":0,"value_bytes":3}),
        json!({"type":"reply","operation":"stat","tag":1,"status":0,"entries":4097}),
        json!({"type":"reply","operation":"stat","tag":1,"status":1,"entries":0}),
        json!({"type":"reply","operation":"addq","tag":1,"status":2,"text":"private"}),
        json!({"type":"reply","operation":"addq","tag":1,"status":2,"result":"stored"}),
        json!(["request", "get", 1]),
    ] {
        reject(&trace(json!([event])));
    }
    let mut v = fixture(PIPELINE);
    v["incomplete"] = json!(false);
    reject(&v);
    v = fixture(PIPELINE);
    v["connections"][0]["socket_cookie"] = json!("123");
    reject(&v);
    assert!(diagnose(&PIPELINE.replacen("\"tag\":", "\"tag\":1,\"tag\":", 1)).is_err());
    assert!(
        diagnose(&PIPELINE.replacen("\"type\":", "\"type\":\"request\",\"type\":", 1)).is_err()
    );
    let mut other = fixture(include_str!(
        "../../docs/fixtures/mysql-evidence-backend-synthetic.json"
    ));
    other["connections"][0]["max_replies_per_segment"] = json!(1);
    assert!(gewyvern::evidence::mysql::diagnose(&other.to_string()).is_err());
    let mut other = fixture(include_str!(
        "../../docs/fixtures/postgres-evidence-backend-synthetic.json"
    ));
    other["connections"][0]["max_replies_per_segment"] = json!(1);
    assert!(gewyvern::evidence::postgres::diagnose(&other.to_string()).is_err());
}

#[test]
fn event_field_order_and_json_escapes_do_not_change_pairing() {
    let input = r#"{"schema_version":1,"kind":"memcached_binary_exchange_trace",
        "connections":[{"events":[
            {"tag":9,"operation":"no\u006fp","type":"re\u0071uest"},
            {"status":0,"tag":9,"type":"reply","operation":"noop"}
        ]}]}"#;
    let report = diagnose(input).unwrap();
    assert_eq!(report.assessment, Assessment::Observed);
    assert_eq!(report.observations[0].replies[0].request_index, Some(0));

    // Borrowed unescaped labels and owned escaped labels have the same contract.
    let escaped = BACKEND.replacen(r#""hit""#, r#""h\u0069t""#, 1);
    assert_eq!(
        json!(diagnose(&escaped).unwrap()),
        json!(diagnose(BACKEND).unwrap())
    );
    assert!(diagnose(&escaped.replace(r#""h\u0069t""#, r#""m\u0069ss""#)).is_err());
}

#[test]
#[ignore = "explicit offline release measurement; no wall-clock CI threshold"]
fn saved_window_profile() {
    for (name, v, expected) in [
        ("backend", full_capture(), 2048),
        ("trace", full_trace(), 8192),
    ] {
        let text = v.to_string();
        let mut samples = Vec::new();
        for i in 0..22 {
            let now = std::time::Instant::now();
            let r = diagnose(std::hint::black_box(&text)).unwrap();
            assert_eq!(r.totals.replies, expected);
            assert_eq!(r.assessment, Assessment::Observed);
            drop(r);
            if i != 0 {
                samples.push(now.elapsed().as_nanos());
            }
        }
        samples.sort_unstable();
        eprintln!(
            "{name}: bytes={} replies={expected} median_ns={}",
            text.len(),
            samples[10]
        );
    }
}
