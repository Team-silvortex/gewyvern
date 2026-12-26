use super::*;

#[test]
fn duplicates_invalid_limits_and_cross_signal_fields_do_not_silently_override_evidence() {
    for list in ["requests", "responses"] {
        let mut d = single_http(200);
        let item = d[list][0].clone();
        d[list].as_array_mut().unwrap().push(item);
        invalid(&d);
    }
    for partial in [
        json!({"rejected_spans":6}),
        json!({"rejected_spans":2, "rejected_data_points":0}),
        json!({"rejected_log_records":2}),
        json!({"rejected_spans":null}),
        json!({"message_present":0}),
        json!({"error_message":"private"}),
        json!([]),
        Value::Null,
    ] {
        let mut d = single_http(200);
        d["responses"][0]["partial_success"] = partial;
        invalid(&d);
    }
    for bad in [
        json!(""),
        json!("+1"),
        json!(" 1"),
        json!("01"),
        json!("-1"),
        json!(1.5),
        json!(true),
        json!(-1),
        json!(9223372036854775808_u64),
        json!("9223372036854775808"),
        json!({"n":1}),
        Value::Null,
    ] {
        let mut d = single_http(200);
        d["requests"][0]["sent_items"] = bad.clone();
        invalid(&d);
        let mut d = single_http(200);
        d["responses"][0]["partial_success"]["rejected_spans"] = bad;
        invalid(&d);
    }
}

#[test]
fn byte_limits_on_the_envelope_and_nested_framed_report_are_independent() {
    let mut raw = HTTP.to_string();
    raw.push_str(&" ".repeat(MAX_REPORT_BYTES as usize - raw.len()));
    assert!(diagnose(&raw).is_ok());
    raw.push(' ');
    assert_eq!(diagnose(&raw).unwrap_err(), InputError::TooLarge);
    let raw = GRPC.replacen(
        "\"events\":",
        &format!("{}\"events\":", " ".repeat(grpc::MAX_REPORT_BYTES as usize)),
        1,
    );
    assert_eq!(
        diagnose(&raw).unwrap_err(),
        InputError::Framed(grpc::InputError::TooLarge)
    );
}

#[test]
fn explicit_positions_are_named_exact_and_must_use_the_right_protocol() {
    for at in [
        json!([0, 1, 0]),
        json!({"connection_index":0,"stream_id":1}),
        json!({"connection_index":0,"event_index":0}),
        json!({"connection_index":0,"stream_id":1,"event_index":0,"socket_transaction_index":0}),
        json!({"connection_index":0,"socket_transaction_index":0}),
        json!({"connection_index":2,"stream_id":1,"event_index":0}),
        json!({"connection_index":0,"stream_id":2,"event_index":0}),
        json!({"connection_index":0,"stream_id":2147483649_u32,"event_index":0}),
        json!({"connection_index":0,"stream_id":1,"event_index":256}),
    ] {
        let mut d = fixture(GRPC);
        d["requests"][0]["at"] = at;
        invalid(&d);
    }
    for field in ["requests", "responses", "source", "kind", "schema_version"] {
        let mut d = fixture(GRPC);
        d.as_object_mut().unwrap().remove(field);
        invalid(&d);
    }
    for path in [
        "",
        "/requests/0",
        "/responses/0",
        "/requests/0/at",
        "/responses/0/partial_success",
    ] {
        let mut d = fixture(GRPC);
        d.pointer_mut(path).unwrap()["payload"] = json!("private");
        invalid(&d);
    }
    for bad in [
        json!("unknown"),
        json!({"logs":null}),
        json!(0),
        Value::Null,
    ] {
        let mut d = fixture(GRPC);
        d["requests"][0]["signal"] = bad;
        invalid(&d);
    }
}

#[test]
fn duplicate_fields_in_the_original_source_and_marker_objects_survive_until_validation() {
    for (raw, field) in [
        (GRPC, "kind"),
        (GRPC, "source"),
        (GRPC, "requests"),
        (GRPC, "responses"),
        (GRPC, "connection_index"),
        (GRPC, "event_index"),
        (GRPC, "sent_items"),
        (GRPC, "partial_success"),
        (GRPC, "rejected_spans"),
        (GRPC, "signal"),
        (GRPC, "grpc_status"),
        (GRPC, "message_octets"),
        (GRPC, "events"),
        (HTTP, "socket_transaction_index"),
        (HTTP, "status"),
        (HTTP, "method"),
        (HTTP2, "stream_id"),
        (HTTP2, "data_octets"),
    ] {
        let raw = fixture(raw).to_string();
        let key = format!("\"{field}\":");
        let changed = raw.replacen(&key, &format!("{key}0,{key}"), 1);
        assert_ne!(raw, changed);
        assert!(diagnose(&changed).is_err(), "accepted duplicate {field}");
    }
}

#[test]
fn an_unpaired_source_cannot_be_promoted_to_delivery_evidence_by_the_envelope() {
    for raw in [
        include_str!("../../docs/fixtures/http-evidence-prefix-synthetic.json"),
        include_str!("../../docs/fixtures/http-evidence-sequence-synthetic.json"),
        include_str!("../../docs/fixtures/http2-evidence-flow-synthetic.json"),
        include_str!("../../docs/fixtures/redis-evidence-pipeline-synthetic.json"),
        GRPC,
    ] {
        let mut d = single_http(200);
        d["source"] = fixture(raw);
        invalid(&d);
    }
    let report = diagnose(GRPC).unwrap();
    invalid(&json!(report));
}

#[test]
fn zero_octet_messages_cannot_describe_positive_items_or_a_partial_success() {
    let mut d = fixture(GRPC);
    d["responses"][1]["partial_success"] = json!({"rejected_log_records":1});
    invalid(&d);
    let mut d = fixture(GRPC);
    let upload = &mut d["source"]["connections"][0]["events"][1];
    upload["frame"]["data_octets"] = json!(5);
    upload["frame"]["flow_controlled_octets"] = json!(5);
    upload["message_headers"][0]["message_octets"] = json!(0);
    invalid(&d);
    d["requests"][2]
        .as_object_mut()
        .unwrap()
        .remove("sent_items");
    invalid(&d);
    let mut d = fixture(HTTP2);
    for i in [2, 6] {
        let mut altered = d.clone();
        let f = &mut altered["source"]["connections"][0]["events"][i]["frame"];
        f["data_octets"] = json!(0);
        f["flow_controlled_octets"] = json!(1);
        invalid(&altered);
    }
    let mut late = d.clone();
    let events = late["source"]["connections"][0]["events"]
        .as_array_mut()
        .unwrap();
    let late_data = events[6].clone();
    events[6]["frame"]["data_octets"] = json!(0);
    events[6]["frame"]["flow_controlled_octets"] = json!(1);
    events.push(late_data);
    assert_eq!(
        diagnose(&late.to_string()).unwrap_err(),
        InputError::InvalidResponse(0)
    );
    d["requests"][0]["sent_items"] = json!(0);
    d["source"]["connections"][0]["events"][2]["frame"]["data_octets"] = json!(0);
    assert_eq!(read(&d).assessment, Assessment::Observed);
}

#[test]
fn dispatch_with_a_known_kind_keeps_the_inner_reader_budget() {
    for raw in [GRPC, HTTP2] {
        let mut doc = fixture(raw);
        let source = doc["source"].take().to_string();
        let envelope = doc.to_string();
        let padding = " ".repeat(http2::MAX_REPORT_BYTES as usize - source.len());
        // Keep padding inside the original source object, not around RawValue.
        let nested = |extra: &str| {
            let inner = format!("{{{padding}{extra}{}", &source[1..]);
            envelope.replacen("\"source\":null", &format!("\"source\":{inner}"), 1)
        };
        assert!(diagnose(&nested("")).is_ok());
        assert_eq!(
            diagnose(&nested(" ")).unwrap_err(),
            InputError::Framed(http2::InputError::TooLarge)
        );
    }
    let mut capture =
        include_str!("../../docs/fixtures/http2-evidence-server-synthetic.json").to_string();
    capture.push_str(&" ".repeat(http2::MAX_REPORT_BYTES as usize - capture.len()));
    assert_eq!(diagnose(&capture).unwrap().scope, Scope::TransportOnly);
    capture.push(' ');
    assert_eq!(
        diagnose(&capture).unwrap_err(),
        InputError::Framed(http2::InputError::TooLarge)
    );
}
