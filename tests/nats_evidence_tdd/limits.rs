use super::*;

fn invalid(v: &Value) {
    assert!(diagnose(&v.to_string()).is_err());
}

#[test]
fn reject_raw_names_content_unknown_envelopes_and_positional_arrays() {
    let good = fixture(sample!("requests"));
    for (path, key) in [
        ("", "summary"),
        ("/connections/0", "local_port"),
        ("/connections/0/events/0", "consumer"),
        ("/connections/0/events/0/frame", "queue_name"),
        ("/connections/0/events/2/frame", "request_id"),
        ("/connections/0/events/4/frame", "data"),
        ("/connections/0/events/4/frame", "headers"),
        ("/connections/0/events/10/frame", "description"),
    ] {
        let mut bad = good.clone();
        bad.pointer_mut(path).unwrap()[key] = json!("private");
        invalid(&bad);
    }
    for (path, val) in [
        ("/kind", json!("nats_evidence")),
        ("/schema_version", json!(2)),
        ("/connections/0", json!([[]])),
        ("/connections/0/events/0", json!([1, sub(0, json!([1]))])),
        (
            "/connections/0/events/0/frame",
            json!(["subscribe", 1, 0, [1]]),
        ),
        ("/connections/0/events/0/frame/sid", json!("private")),
        ("/connections/0/events/0/frame/filter", json!("private.*")),
        ("/connections/0/events/2/frame/reply_subject", Value::Null),
        ("/connections/0/events/2/frame/reply_subject", json!(["*"])),
        ("/connections/0/events/2/frame/subject", json!([">"])),
        (
            "/connections/0/events/2/frame/payload_bytes",
            json!(1048577),
        ),
        ("/connections/0/events/4/frame/publish_order", Value::Null),
        ("/connections/0/events/10/frame/status", json!(200)),
        ("/connections/0/events/10/frame/header_bytes", json!(15)),
        ("/connections/0/events/10/frame/payload_bytes", json!(1)),
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(path).unwrap() = val;
        invalid(&bad);
    }
    for bad in [
        json!({"type":"subscribe","sid":1,"queue":null,"filter":[1]}),
        json!({"type":"unsubscribe","sid":1,"max_messages":0}),
        json!({"type":"response","subject":[9],"request_order":null,"payload_bytes":0}),
        json!({"type":"response","subject":[9],"payload_bytes":0,"header_bytes":null}),
        json!({"type":"message","subject":[1],"sid":1,"payload_bytes":0,"status":503}),
    ] {
        invalid(&trace(vec![vec![at(1, bad)]]));
    }
    invalid(&json!(read(sample!("requests"))));
    assert!(
        diagnose(include_str!(
            "../../docs/fixtures/amqp-evidence-channels-synthetic.json"
        ))
        .is_err()
    );
}

#[test]
fn order_is_global_and_unsigned_but_never_an_array_index() {
    let mut v = fixture(sample!("fanout"));
    v["connections"][1]["events"][0]["order"] = json!(2);
    assert!(matches!(
        diagnose(&v.to_string()),
        Err(InputError::InvalidEvent(1, 1))
    ));
    v["connections"][1]["events"][0]["order"] = json!(5);
    invalid(&v);
    let v = trace(vec![
        vec![at(1, publish(json!([0])))],
        vec![at(1, publish(json!([1])))],
    ]);
    assert!(matches!(
        diagnose(&v.to_string()),
        Err(InputError::InvalidEvent(1, 0))
    ));
    let r = run(vec![
        vec![at(0, sub(u32::MAX, json!([0])))],
        vec![at(u32::MAX, publish(json!([1])))],
    ]);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(
        read(&trace(vec![vec![]]).to_string()).assessment,
        Assessment::NoObservations
    );
}

#[test]
fn token_and_input_byte_limits_are_inclusive() {
    for tokens in [
        json!([]),
        json!(["private"]),
        json!([1, null]),
        json!([{}]),
        json!([1.0]),
        json!([true]),
        json!([u32::MAX as u64 + 1]),
        json!([-1]),
        json!([">", 0]),
        json!([">", ">"]),
        json!(vec![1; 33]),
    ] {
        invalid(&trace(vec![vec![at(1, sub(1, tokens))]]));
    }
    let filter = json!(vec![u32::MAX; 32]);
    let mut full = trace(vec![vec![
        at(1, sub(0, filter.clone())),
        at(2, publish(filter.clone())),
        at(3, msg(0, filter, 2)),
    ]])
    .to_string();
    full.push_str(&" ".repeat(MAX_REPORT_BYTES as usize - full.len()));
    assert_eq!(read(&full).assessment, Assessment::Observed);
    full.push(' ');
    assert!(matches!(diagnose(&full), Err(InputError::TooLarge)));
    invalid(&trace(vec![vec![]; 65]));
    invalid(&trace(vec![
        (0..257).map(|i| at(i, publish(json!([0])))).collect(),
    ]));
}

#[test]
fn duplicate_trace_fields_are_not_last_writer_wins() {
    let original = sample!("requests");
    for key in [
        "kind",
        "schema_version",
        "connections",
        "events",
        "order",
        "frame",
        "type",
        "sid",
        "subject",
        "reply_subject",
        "publish_order",
        "payload_bytes",
        "request_order",
        "status",
    ] {
        let key = format!("\"{key}\":");
        let text = original.replacen(&key, &format!("{key}0,{key}"), 1);
        assert_ne!(text, original);
        assert!(diagnose(&text).is_err(), "{key}");
    }
}
