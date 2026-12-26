use super::*;

fn valid() -> Value {
    trace(vec![vec![
        send(0, 1, vec![batch(0, 0, 4)]),
        response(0, vec![reply(0, 0, 0)]),
    ]])
}

fn invalid(doc: &Value) {
    assert!(
        diagnose(&doc.to_string()).is_err(),
        "accepted invalid input"
    );
}

#[test]
fn shape_counts_exact_fields_and_metadata_only_are_enforced() {
    for (path, value) in [
        ("/kind", json!("kafka_evidence")),
        ("/schema_version", json!(2)),
        ("/connections/0", json!([[]])),
        (
            "/connections/0/events/0",
            json!(["produce_request", 0, 1, []]),
        ),
        ("/connections/0/events/0/type", json!("fetch_request")),
        ("/connections/0/events/0/acks", json!(2)),
        ("/connections/0/events/0/acks", json!(-2)),
        ("/connections/0/events/0/acks", json!("all")),
        (
            "/connections/0/events/1/correlation_id",
            json!(2147483648_u64),
        ),
        ("/connections/0/events/0/partitions", json!([])),
        ("/connections/0/events/0/partitions/0", json!([0, 0, 4])),
        ("/connections/0/events/0/partitions/0/partition", json!(-1)),
        (
            "/connections/0/events/0/partitions/0/partition",
            json!(2147483648_u64),
        ),
        (
            "/connections/0/events/0/partitions/0/record_count",
            json!(0),
        ),
        (
            "/connections/0/events/0/partitions/0/record_count",
            json!(2147483648_u64),
        ),
        (
            "/connections/0/events/1/partitions/0/error_code",
            json!(-32769),
        ),
        (
            "/connections/0/events/1/partitions/0/error_code",
            json!(32768),
        ),
    ] {
        let mut doc = valid();
        *doc.pointer_mut(path).unwrap() = value;
        invalid(&doc);
    }
    for (path, field) in [
        ("", "exchange_summary"),
        ("/connections/0", "socket_cookie"),
        ("/connections/0/events/0", "client_id"),
        ("/connections/0/events/0/partitions/0", "topic_name"),
        ("/connections/0/events/0/partitions/0", "records"),
        ("/connections/0/events/0/partitions/0", "key"),
        ("/connections/0/events/1/partitions/0", "error_message"),
    ] {
        let mut doc = valid();
        doc.pointer_mut(path).unwrap()[field] = json!("private");
        invalid(&doc);
    }
    invalid(&json!(diagnose(sample!("produce")).unwrap()));
    assert!(
        diagnose(include_str!(
            "../../docs/fixtures/mqtt-evidence-resume-synthetic.json"
        ))
        .is_err()
    );
}

#[test]
fn repeated_fields_and_duplicate_keys_inside_a_partition_list_are_invalid() {
    for field in [
        "kind",
        "connections",
        "events",
        "correlation_id",
        "acks",
        "type",
        "partitions",
        "topic_index",
        "partition",
        "record_count",
        "error_code",
        "retry_of",
        "connection_index",
        "event_index",
        "base_offset",
        "record_error_count",
    ] {
        let key = format!("\"{field}\":");
        let dup = sample!("produce").replacen(&key, &format!("{key}0,{key}"), 1);
        assert_ne!(dup, sample!("produce"));
        assert!(diagnose(&dup).is_err(), "accepted duplicate {field}");
    }
    for j in [0, 1] {
        let mut doc = valid();
        let entries = doc["connections"][0]["events"][j]["partitions"]
            .as_array_mut()
            .unwrap();
        entries.push(entries[0].clone());
        invalid(&doc);
    }
}

#[test]
fn optional_fields_are_not_nullable_and_errors_cannot_outnumber_records() {
    for pos in [
        Value::Null,
        json!([0, 1]),
        json!({"connection_index":0}),
        json!({"connection_index":64,"event_index":2}),
        json!({"connection_index":0,"event_index":256}),
    ] {
        let mut doc = valid();
        doc["connections"][0]["events"][0]["partitions"][0]["retry_of"] = pos;
        invalid(&doc);
    }
    for (code, key, val) in [
        (0, "base_offset", json!(-2)),
        (0, "base_offset", Value::Null),
        (0, "base_offset", json!(9223372036854775808_u64)),
        (0, "record_error_count", json!(1)),
        (87, "record_error_count", json!(5)),
        (87, "record_error_count", Value::Null),
    ] {
        let mut doc = valid();
        let p = &mut doc["connections"][0]["events"][1]["partitions"][0];
        p["error_code"] = json!(code);
        p[key] = val;
        invalid(&doc);
    }
    let mut doc = valid();
    doc["connections"][0]["events"][1]["partitions"][0]["base_offset"] = json!(i64::MAX);
    let result = json!(diagnose(&doc.to_string()).unwrap());
    assert_eq!(
        result["observations"][0]["events"][1]["partitions"][0]["base_offset"],
        i64::MAX.to_string()
    );
}

#[test]
fn hard_limits_are_inclusive() {
    let mut text = valid().to_string();
    text.push_str(&" ".repeat(MAX_REPORT_BYTES as usize - text.len()));
    assert!(diagnose(&text).is_ok());
    text.push(' ');
    assert_eq!(diagnose(&text).unwrap_err(), InputError::TooLarge);
    invalid(&trace(vec![vec![]; 65]));
    invalid(&trace(vec![vec![timeout(7, 0); 257]]));
    for event in [
        send(7, 0, (0..65).map(|p| batch(1, p, 1)).collect()),
        response(7, (0..65).map(|p| reply(1, p, 0)).collect()),
        timeout(7, 256),
    ] {
        invalid(&trace(vec![vec![event]]));
    }
}
