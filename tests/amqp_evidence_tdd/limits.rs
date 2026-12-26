use super::*;

fn invalid(v: &Value) {
    assert!(diagnose(&v.to_string()).is_err(), "unexpected acceptance");
}

#[test]
fn only_named_redacted_observations_and_exact_fields_are_accepted() {
    let good = rows(vec![vec![
        on(1, publish(1)),
        on(1, ack("broker", 1, false)),
        on(1, subscribe(0, false)),
        on(1, delivery(0, 1)),
        on(1, reject(1, true)),
        on(1, json!({"type":"channel_close"})),
    ]]);
    assert_eq!(read(&good.to_string()).assessment, Assessment::Observed);
    for (path, value) in [
        ("/kind", json!("amqp_evidence")),
        ("/schema_version", json!(2)),
        ("/connections/0", json!([[]])),
        ("/connections/0/events/0", json!([1, 0, publish(1)])),
        (
            "/connections/0/events/0/frame",
            json!(["basic_publish", true, true, "1"]),
        ),
        ("/connections/0/events/0/channel", json!(0)),
        ("/connections/0/events/0/channel", json!(65536)),
        ("/connections/0/events/0/frame/type", json!("publish")),
        ("/connections/0/events/0/frame/confirm_mode", json!(false)),
        ("/connections/0/events/1/frame/from", json!({"broker":null})),
        ("/connections/0/events/1/frame/multiple", json!(1)),
        ("/connections/0/events/2/frame/no_wait", json!("false")),
        ("/connections/0/events/3/frame/delivery_tag", json!(0)),
        ("/connections/0/events/4/frame/delivery_tag", json!(0)),
    ] {
        let mut v = good.clone();
        *v.pointer_mut(path).unwrap() = value;
        invalid(&v);
    }
    for (path, key) in [
        ("", "exchange_summary"),
        ("/connections/0", "socket_cookie"),
        ("/connections/0/events/0", "payload"),
        ("/connections/0/events/0/frame", "routing_key"),
        ("/connections/0/events/0/frame", "exchange"),
        ("/connections/0/events/0/frame", "body"),
        ("/connections/0/events/1/frame", "requeue"),
        ("/connections/0/events/2/frame", "queue"),
        ("/connections/0/events/3/frame", "consumer_tag"),
        ("/connections/0/events/4/frame", "multiple"),
        ("/connections/0/events/5/frame", "reply_text"),
    ] {
        let mut v = good.clone();
        v.pointer_mut(path).unwrap()[key] = json!("private");
        invalid(&v);
    }
    invalid(&json!(read(&good.to_string())));
    assert!(
        diagnose(include_str!(
            "../../docs/fixtures/kafka-evidence-produce-synthetic.json"
        ))
        .is_err()
    );
}

#[test]
fn no_duplicate_keys_or_positional_links() {
    for key in [
        "kind",
        "schema_version",
        "connections",
        "events",
        "channel",
        "frame",
        "type",
        "consumer_index",
        "delivery_tag",
        "redelivered",
        "redelivery_of",
        "connection_index",
        "event_index",
        "requeue",
        "from",
        "multiple",
    ] {
        let key = format!("\"{key}\":");
        let text = sample!("redelivery").replacen(&key, &format!("{key}0,{key}"), 1);
        assert_ne!(text, sample!("redelivery"));
        assert!(diagnose(&text).is_err(), "duplicate {key}");
    }
    for link in [
        Value::Null,
        json!([0, 4]),
        json!({"event_index":4}),
        json!({"connection_index":0,"event_index":256}),
        json!({"connection_index":64,"event_index":4}),
        json!({"connection_index":0,"event_index":4,"message_id":"private"}),
    ] {
        let mut v: Value = serde_json::from_str(sample!("redelivery")).unwrap();
        v["connections"][0]["events"][12]["frame"]["redelivery_of"] = link;
        invalid(&v);
    }
    let mut v: Value = serde_json::from_str(sample!("redelivery")).unwrap();
    v["connections"][0]["events"][12]["frame"]["redelivered"] = json!(false);
    invalid(&v);
}

#[test]
fn canonical_namespaces_are_exact_even_beyond_javascript_precision() {
    let max = u64::MAX;
    let mut a = ack("broker", max, false);
    a["delivery_tag"] = json!(max.to_string());
    let r = run(vec![
        on(65535, subscribe(u32::MAX, false)),
        on(65535, delivery(u32::MAX, max)),
        on(65535, publish(max - 1)),
        on(65535, publish(max)),
        on(65535, a),
        on(65535, ack("broker", max - 1, false)),
        on(65535, reject(max, false)),
    ]);
    assert_eq!(r.assessment, Assessment::Observed);
    let out = json!(r);
    let req = &out["exchange_summary"]["requests"];
    assert_eq!(req[1]["delivery_tag"], max.to_string());
    assert_eq!(req[2]["publish_sequence"], (max - 1).to_string());
    assert_eq!(req[3]["publish_sequence"], max.to_string());
    assert_eq!(req[2]["response_event_index"], 5);
    assert_eq!(req[3]["response_event_index"], 4);
    assert_eq!(
        out["observations"][0]["events"][1]["frame"]["delivery_tag"],
        max.to_string()
    );
    for val in [
        json!("+1"),
        json!("-0"),
        json!(-1),
        json!(""),
        json!("0"),
        json!("01"),
        json!(" 2"),
        json!("1."),
        json!("18446744073709551616"),
        json!(1.0),
        json!(true),
        Value::Null,
    ] {
        let mut v = publish(1);
        v["publish_sequence"] = val.clone();
        invalid(&rows(vec![vec![on(1, v)]]));
        let mut a = ack("broker", 1, true);
        a["delivery_tag"] = val;
        invalid(&rows(vec![vec![on(1, a)]]));
    }
    for f in [
        ack("client", 0, false),
        nack("client", 0, false, true),
        nack("broker", 0, true, true),
    ] {
        invalid(&rows(vec![vec![on(1, f)]]));
    }
}

#[test]
fn empty_only_control_and_orphan_have_no_positive_observations() {
    for events in [vec![], vec![on(1, json!({"type":"channel_close"}))]] {
        assert_eq!(run(events).assessment, Assessment::NoObservations);
    }
    let r = run(vec![on(1, ack("client", 1, false))]);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0]);
    assert_eq!(r.exchange_summary.unwrap().delivery_acked, 0);
}

#[test]
fn reader_and_cli_share_the_same_inclusive_limits() {
    let mut text = sample!("channels").to_owned();
    text.push_str(&" ".repeat(MAX_REPORT_BYTES as usize - text.len()));
    assert!(diagnose(&text).is_ok());
    text.push(' ');
    assert_eq!(diagnose(&text).unwrap_err(), InputError::TooLarge);
    invalid(&rows(vec![vec![]; 65]));
    invalid(&rows(vec![vec![on(1, ack("broker", 1, false)); 257]]));
}
