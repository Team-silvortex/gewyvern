use super::*;
use gewyvern::evidence::grpc::MAX_REPORT_BYTES;

fn filled() -> Value {
    let mut events = Vec::new();
    for id in (1..256).step_by(2) {
        let mut request = open(id);
        request["frame"]["end_stream"] = json!(true);
        events.push(request);
    }
    for id in (1..256).step_by(2).rev() {
        events.push(immediate(id, 200, if id % 4 == 1 { 14 } else { 0 }));
    }
    json!({"schema_version":1,"kind":"grpc_exchange_trace","connections":vec![json!({"events":events});64]})
}

fn many_messages() -> Value {
    let mut events = vec![open(1), sent(1), response(1, 200, false)];
    for _ in 0..16 {
        events.push(data("server", 1, 160, false, &[0; 32]));
    }
    events.push(trailers(1, 0));
    json!({"schema_version":1,"kind":"grpc_exchange_trace","connections":vec![json!({"events":events});64]})
}

#[test]
fn report_event_connection_and_message_limits_are_inclusive_and_independent() {
    let doc = filled();
    assert!(doc.to_string().len() < MAX_REPORT_BYTES as usize);
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.requests.len(), s.status_ok, s.http_200_rpc_errors),
        (8192, 4096, 4096)
    );
    assert_eq!(
        r.transport.exchange_summary.unwrap().peak_open_requests,
        128
    );
    assert_eq!(s.requests[8191].connection_index, 63);
    assert_eq!(s.requests[8191].status_at, Some(128));
    let r = read(&many_messages());
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.server.completed, s.server.empty, s.repeated_server),
        (32768, 32768, 64)
    );
    invalid(&trace(vec![
        open(1),
        data("client", 1, 165, true, &[0; 33]),
        immediate(1, 200, 0),
    ]));
    invalid(&trace(vec![reset("server", 1, 8); 257]));
    invalid(
        &json!({"schema_version":1,"kind":"grpc_exchange_trace","connections":vec![json!({"events":[open(1)]});65]}),
    );
    let mut raw = STATUS.to_string();
    raw.push_str(&" ".repeat(MAX_REPORT_BYTES as usize - raw.len()));
    assert!(diagnose(&raw).is_ok());
    raw.push(' ');
    assert_eq!(diagnose(&raw).unwrap_err(), InputError::TooLarge);
}

#[test]
fn explicit_request_and_terminal_markers_are_required_in_the_right_places() {
    let mut doc = fixture(STATUS);
    doc["connections"][0]["events"][0]
        .as_object_mut()
        .unwrap()
        .remove("grpc_request");
    invalid(&doc);
    let mut doc = fixture(STATUS);
    doc["connections"][0]["events"][1]
        .as_object_mut()
        .unwrap()
        .remove("message_headers");
    invalid(&doc);
    for (i, key, value) in [
        (0, "grpc_request", json!(false)),
        (0, "grpc_request", Value::Null),
        (2, "grpc_status", json!(7)),
        (4, "grpc_status", json!(0)),
        (6, "grpc_status", json!(1)),
        (7, "grpc_status", json!(0)),
        (8, "grpc_status", json!(17)),
        (8, "grpc_status", json!(-1)),
        (8, "grpc_status", json!("0")),
        (8, "grpc_status", Value::Null),
        (8, "grpc_request", json!(true)),
        (8, "message_headers", json!([])),
        (1, "message_headers", json!([{"message_octets":1}])),
        (
            1,
            "message_headers",
            json!([{"compressed":false,"message_octets":4294967296_u64}]),
        ),
        (1, "message_headers", json!([[false, 1]])),
        (1, "message_headers", Value::Null),
        (
            7,
            "message_headers",
            json!([{"compressed":0,"message_octets":4}]),
        ),
    ] {
        let mut doc = fixture(STATUS);
        doc["connections"][0]["events"][i][key] = value;
        invalid(&doc);
    }
    let mut trailer = trailers(1, 7);
    trailer["from"] = json!("client");
    invalid(&trace(vec![open(1), trailer]));
    let mut raw = fixture(include_str!(
        "../../docs/fixtures/http2-evidence-ordered-synthetic.json"
    ));
    raw["kind"] = json!("grpc_exchange_trace");
    invalid(&raw);
    let mut raw = fixture(STREAMING);
    raw["kind"] = json!("http2_exchange_trace");
    assert!(http2::diagnose(&raw.to_string()).is_err());
}

#[test]
fn duplicate_keys_wrong_objects_or_unsanitized_data_never_reach_output() {
    for path in [
        "",
        "/connections/0",
        "/connections/0/events/0",
        "/connections/0/events/0/frame",
        "/connections/0/events/7/message_headers/0",
    ] {
        for key in [
            "path",
            "method",
            "message",
            "grpc-message",
            "metadata",
            "grpc-status-details-bin",
            "payload",
        ] {
            let mut doc = fixture(STATUS);
            doc.pointer_mut(path).unwrap()[key] = json!("private text");
            invalid(&doc);
        }
    }
    for field in [
        "kind",
        "connections",
        "events",
        "frame",
        "grpc_request",
        "grpc_status",
        "message_headers",
        "compressed",
        "message_octets",
    ] {
        let key = format!("\"{field}\":");
        let raw = STATUS.replacen(&key, &format!("{key}0,{key}"), 1);
        assert_ne!(raw, STATUS);
        assert!(diagnose(&raw).is_err());
    }
    for key in ["schema_version", "kind", "connections"] {
        let mut doc = fixture(STATUS);
        doc.as_object_mut().unwrap().remove(key);
        invalid(&doc);
    }
    for path in [
        "/connections/0",
        "/connections/0/events/0",
        "/connections/0/events/0/frame",
    ] {
        let mut doc = fixture(STATUS);
        let source = doc.pointer_mut(path).unwrap();
        *source = Value::Array(source.as_object().unwrap().values().cloned().collect());
        invalid(&doc);
    }
    let mut wrong = fixture(STATUS);
    wrong["schema_version"] = json!(2);
    invalid(&wrong);
    invalid(&trace(Vec::new()));
    let empty = read(&json!({"kind":"grpc_exchange_trace","schema_version":1,"connections":[]}));
    assert_eq!(empty.assessment, Assessment::NoObservations);
}

#[test]
fn unrelated_summaries_and_invalid_http2_accounting_cannot_create_evidence() {
    for raw in [
        include_str!("../../docs/fixtures/mqtt-evidence-backend-synthetic.json"),
        include_str!("../../docs/fixtures/http-evidence-timing-synthetic.json"),
    ] {
        assert!(diagnose(raw).is_err());
    }
    let mut raw = fixture(include_str!(
        "../../docs/fixtures/http2-evidence-flow-synthetic.json"
    ));
    raw["connections"][0]["server"]["data_accounting"]["data_octets"] = json!("0");
    invalid(&raw);
    for (path, wrong) in [
        ("/connections/0/events/0/frame/stream_id", json!(2)),
        ("/connections/0/events/4/frame/status", json!(101)),
        ("/connections/0/events/5/from", json!("client")),
        (
            "/connections/0/events/7/frame/flow_controlled_octets",
            json!(7),
        ),
        (
            "/connections/0/events/7/frame/flow_controlled_octets",
            json!(266),
        ),
        ("/connections/0/events/7/frame/data_octets", json!(16385)),
    ] {
        let mut raw = fixture(STATUS);
        *raw.pointer_mut(path).unwrap() = wrong;
        invalid(&raw);
    }
}

#[test]
#[ignore = "local in-memory measurement, not a CI threshold"]
fn saved_window_profile() {
    for (label, input) in [("reverse", filled()), ("messages", many_messages())] {
        let raw = input.to_string();
        let run = || {
            drop(std::hint::black_box(
                diagnose(std::hint::black_box(&raw)).unwrap(),
            ))
        };
        run();
        let mut times = [0; 21];
        for sample in &mut times {
            let start = std::time::Instant::now();
            run();
            *sample = start.elapsed().as_nanos();
        }
        times.sort_unstable();
        println!("{label} bytes={} median_ns={}", raw.len(), times[10]);
    }
}
