use super::*;
use gewyvern::evidence::http2::MAX_REPORT_BYTES;

fn repeat_capture(mut doc: Value, count: usize) -> Value {
    let mut row = doc["connections"][0].take();
    doc["connections"] = Value::Array(
        (1..=count)
            .map(|n| {
                row["socket_cookie"] = json!(n.to_string());
                row.clone()
            })
            .collect(),
    );
    doc
}

fn full_capture() -> Value {
    let mut doc = fixture(FLOW);
    let row = &mut doc["connections"][0];
    for side in ["client", "server"] {
        row[side] = json!({
            "outcome":"framed","payload_segments":2,
            "events":(0..24).map(|n|json!({"type":"data","stream_id":n*2+1,
                "flow_controlled_octets":1024,"data_octets":1024,"end_stream":true})).collect::<Vec<_>>(),
            "data_accounting":{"frames":24,"data_octets":"24576","flow_controlled_octets":"24576",
                "padding_overhead_octets":"0"}
        });
    }
    repeat_capture(doc, 64)
}

fn full_trace() -> Value {
    let mut events: Vec<_> = (0..128)
        .map(|n| {
            json!({"from":"client","frame":{
        "type":"request_headers","stream_id":n*2+1,"end_stream":true}})
        })
        .collect();
    events.extend((0..128).rev().map(|n| {
        json!({"from":"server","frame":{
        "type":"response_headers","stream_id":n*2+1,"status":200,"end_stream":true}})
    }));
    let mut doc = fixture(ORDERED);
    doc["connections"] = Value::Array(vec![json!({"events":events}); 64]);
    doc
}

#[test]
fn one_sided_rows_consume_only_their_real_map_and_each_direction_is_bounded() {
    let mut doc = repeat_capture(fixture(FLOW), 128);
    let missing = json!({"outcome":"not_observed","events":[]});
    doc["incomplete"] = json!(true);
    for (i, row) in doc["connections"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        row[if i < 64 { "server" } else { "client" }] = missing.clone();
    }
    let r = read(&doc);
    assert_eq!(r.connections, 128);
    assert_eq!(r.gap_connection_indexes.len(), 128);
    for side in ["server", "client"] {
        let mut excess = doc.clone();
        excess["connections"][if side == "server" { 0 } else { 64 }][side] =
            fixture(FLOW)["connections"][0][side].clone();
        assert_eq!(
            diagnose(&excess.to_string()).unwrap_err(),
            InputError::InconsistentCoverage
        );
    }
    doc["connections"][0]["client"] = missing;
    bad(&doc);
    bad(&repeat_capture(fixture(SERVER), 65));
    bad(&repeat_capture(fixture(FLOW), 65));
    let mut doc = full_capture();
    let r = read(&doc);
    assert_eq!(
        (r.totals.server.events, r.totals.client.events),
        (1536, 1536)
    );
    for side in ["client", "server"] {
        let row = &mut doc["connections"][63][side];
        row["events"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"rst_stream","stream_id":1,"error_code":8}));
        bad(&doc);
        doc["connections"][63][side]["events"]
            .as_array_mut()
            .unwrap()
            .pop();
    }
}

#[test]
fn trace_has_a_separate_size_and_event_budget() {
    let mut doc = full_trace();
    let r = read(&doc);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.requests.len(),
            s.complete,
            s.multiplexed_connections,
            s.peak_open_requests
        ),
        (8192, 8192, 64, 128)
    );
    assert_eq!(s.requests[8191].response_headers_at, Some(128));
    assert_eq!(s.requests[8191].connection_index, 63);
    let last = doc["connections"][63].clone();
    doc["connections"].as_array_mut().unwrap().push(last);
    bad(&doc);
    doc["connections"].as_array_mut().unwrap().pop();
    doc["connections"][63]["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"server","frame":{
        "type":"goaway","last_stream_id":255,"error_code":0}}));
    bad(&doc);
    let mut text = FLOW.to_string();
    text.push_str(&" ".repeat(MAX_REPORT_BYTES as usize - text.len()));
    assert!(diagnose(&text).is_ok());
    text.push(' ');
    assert_eq!(diagnose(&text).unwrap_err(), InputError::TooLarge);
}

#[test]
fn wrong_source_identity_shape_direction_or_scope_fails_closed() {
    for (raw, path, value) in [
        (SERVER, "/schema_version", json!(2)),
        (
            SERVER,
            "/scope",
            json!("ipv4_loopback_client_bidirectional"),
        ),
        (FLOW, "/scope", json!("ipv4_loopback_client_ingress")),
        (FLOW, "/cgroup", json!("relative")),
        (FLOW, "/remote_tcp_port", json!(0)),
        (RESETS, "/connections/1/socket_cookie", json!("82004")),
        (FLOW, "/connections/0/socket_cookie", json!("01")),
        (FLOW, "/connections/0/socket_cookie", json!("0")),
        (FLOW, "/connections/0/local_port", json!(0)),
        (FLOW, "/connections/0/server/payload_segments", json!(0)),
        (FLOW, "/connections/0/client", json!(["framed", []])),
        (
            FLOW,
            "/connections/0/client/events/0",
            json!(["settings_initial_window_size", 16, -65519]),
        ),
        (FLOW, "/connections/0/server/events/0/stream_id", json!(0)),
        (
            FLOW,
            "/connections/0/server/events/0/stream_id",
            json!(2147483648_u32),
        ),
        (
            FLOW,
            "/connections/0/client/events/2/increment_octets",
            json!(0),
        ),
        (
            FLOW,
            "/connections/0/client/events/2/increment_octets",
            json!(2147483648_u32),
        ),
        (
            FLOW,
            "/connections/0/client/events/0/delta_octets",
            json!(-1),
        ),
        (
            FLOW,
            "/connections/0/client/events/0/initial_window_octets",
            json!(2147483648_u32),
        ),
        (
            FLOW,
            "/connections/0/server/events/0/data_octets",
            json!(17),
        ),
        (
            FLOW,
            "/connections/0/server/events/0/flow_controlled_octets",
            json!(16385),
        ),
        (
            FLOW,
            "/connections/0/server/events/0/flow_controlled_octets",
            json!(273),
        ),
        (
            GAPS,
            "/connections/0/server/sequence_context/previous_close_flags",
            json!(2),
        ),
        (GAPS, "/connections/0/server/outcome", json!("framed")),
        (
            GAPS,
            "/connections/0/server/events",
            json!([{"type":"rst_stream","stream_id":1,"error_code":8}]),
        ),
        (ORDERED, "/connections/0/events", json!([])),
        (ORDERED, "/connections/0/events/1/from", json!("server")),
        (
            ORDERED,
            "/connections/0/events/1/from",
            json!({"client":null}),
        ),
        (ORDERED, "/connections/0/events/1/frame/stream_id", json!(2)),
        (ORDERED, "/connections/0/events/3/frame/status", json!(101)),
        (
            ORDERED,
            "/connections/0/events/3/frame/end_stream",
            json!(true),
        ),
        (ORDERED, "/connections/0/events/4/frame/status", json!(600)),
        (ORDERED, "/connections/0/events/4/from", json!("client")),
        (
            ORDERED,
            "/connections/0/events/4/frame/type",
            json!({"response_headers":null}),
        ),
        (
            ORDERED,
            "/connections/0/events/2/frame",
            json!({"type":"end_stream","stream_id":3,"frame":"headers"}),
        ),
        (
            PUSH,
            "/connections/0/server/events/0/promised_stream_id",
            json!(3),
        ),
    ] {
        bad(&changed(raw, path, value));
    }
    for (raw, kind) in [
        (FLOW, "http2_stream_directions"),
        (RESETS, "http2_stream_flow"),
        (PUSH, "http2_stream_directions"),
        (SERVER, "http2_stream_flow"),
        (ORDERED, "http2_server_frames"),
    ] {
        bad(&changed(raw, "/kind", json!(kind)));
    }
    for (raw, path) in [
        (FLOW, "/connections/0/server/events/0"),
        (PUSH, "/connections/0/push_settings/promises/0"),
        (ORDERED, "/connections/0/events/0/frame"),
        (SERVER, "/connections/0"),
    ] {
        let mut doc = fixture(raw);
        doc.pointer_mut(path).unwrap()["untrusted_header"] = json!("must-not-be-printed");
        bad(&doc);
    }
}

#[test]
fn frame_tags_are_strings_and_every_variant_has_one_exact_field_set() {
    let mut examples = std::collections::BTreeMap::new();
    let mut keys = std::collections::BTreeMap::new();
    for (raw, path) in [
        (SERVER, "/connections/0/events"),
        (PUSH, "/connections/0/server/events"),
        (ORDERED, "/connections/0/events"),
    ] {
        let mut doc = fixture(raw);
        if raw == ORDERED {
            doc.pointer_mut(path)
                .unwrap()
                .as_array_mut()
                .unwrap()
                .push(json!({"from":"client","frame":{"type":"trailers","stream_id":5}}));
        }
        for (i, event) in doc
            .pointer(path)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let at = if raw == ORDERED {
                format!("{path}/{i}/frame")
            } else {
                format!("{path}/{i}")
            };
            let frame = if raw == ORDERED {
                &event["frame"]
            } else {
                event
            };
            keys.extend(frame.as_object().unwrap().clone());
            examples.insert(
                frame["type"].as_str().unwrap().to_owned(),
                (doc.clone(), at),
            );
        }
    }
    assert_eq!(examples.len(), 10);
    for (doc, path) in examples.into_values() {
        for (key, value) in &keys {
            let mut changed = doc.clone();
            let frame = changed.pointer_mut(&path).unwrap().as_object_mut().unwrap();
            if frame.remove(key).is_none() {
                frame.insert(key.to_owned(), value.clone());
            }
            bad(&changed);
            changed.pointer_mut(&path).unwrap()[key] = Value::Null;
            bad(&changed);
        }
        for tag in 0..10 {
            let mut changed = doc.clone();
            changed.pointer_mut(&path).unwrap()["type"] = json!(tag);
            bad(&changed);
        }
    }
}

#[test]
fn push_join_status_never_accepts_a_numeric_or_structured_tag() {
    for tag in [json!(3), json!({"framed":null}), Value::Null] {
        bad(&changed(PUSH, "/connections/0/push_settings/status", tag));
    }
}

#[test]
fn direction_and_frame_duplicates_are_errors_regardless_of_order() {
    for raw in [SERVER, FLOW, PUSH, ORDERED] {
        let reordered = fixture(raw);
        assert_eq!(json!(read(&reordered)), json!(diagnose(raw).unwrap()));
        for (key, extra) in [
            ("type", "\"rst_stream\""),
            ("stream_id", "1"),
            ("connections", "[]"),
        ] {
            let key = format!("\"{key}\":");
            let dup = raw.replacen(&key, &format!("{key}{extra},{key}"), 1);
            assert_ne!(raw, dup);
            assert!(diagnose(&dup).is_err());
        }
    }
    assert!(diagnose(&FLOW.replace("\"data\"", "\"d\\u0061ta\"")).is_ok());
}

#[test]
fn summaries_cannot_override_events_even_in_the_last_row() {
    for (path, value) in [
        ("server/data_accounting/data_octets", json!("43")),
        (
            "server/data_accounting/flow_controlled_octets",
            json!("045"),
        ),
        ("server/data_accounting/padding_overhead_octets", json!("3")),
        ("server/data_accounting/frames", json!(5)),
        ("server/padded_frames/data", json!(2)),
        ("server/data_accounting", Value::Null),
        ("server/data_accounting", json!([4, "44", "46", "2"])),
        (
            "client/window_updates/streams/increment_octets",
            json!("15"),
        ),
        (
            "client/window_updates/connection/increment_octets",
            json!(37),
        ),
        ("client/window_updates/connection/frames", json!(2)),
        ("client/window_updates/connection", Value::Null),
        ("client/window_updates", json!({})),
    ] {
        bad(&changed(FLOW, &format!("/connections/0/{path}"), value));
    }
    for (side, field) in [
        ("client", "window_updates"),
        ("server", "padded_frames"),
        ("server", "data_accounting"),
    ] {
        let mut v = repeat_capture(fixture(FLOW), 64);
        v["connections"][63][side]
            .as_object_mut()
            .unwrap()
            .remove(field);
        bad(&v);
    }
    let mut doc = fixture(GAPS);
    doc["connections"][0]["server"]["priority_headers"] = json!(1);
    bad(&doc);
    doc["connections"][0]["server"] =
        json!({"outcome":"not_observed","events":[],"payload_segments":1});
    bad(&doc);
}

#[test]
fn maximum_aggregate_grants_are_exact_beyond_u64_and_do_not_become_per_stream() {
    let mut doc = fixture(SERVER);
    let per_row = u128::from(u32::MAX) * u128::from(i32::MAX as u32);
    doc["connections"][0]["window_updates"] =
        json!({"streams":{"frames":u32::MAX,"increment_octets":per_row.to_string()}});
    let r = read(&repeat_capture(doc.clone(), 64));
    assert_eq!(r.totals.server.stream_grants.increment_octets, 64 * per_row);
    assert_eq!(
        json!(&r)["totals"]["server"]["stream_grants"]["increment_octets"],
        (64 * per_row).to_string()
    );
    assert!(
        r.observations[0]
            .streams
            .iter()
            .all(|s| s.server.granted_to_peer.is_none())
    );
    doc["connections"][0]["window_updates"]["streams"]["increment_octets"] =
        json!((per_row + 1).to_string());
    bad(&doc);
}

#[test]
#[ignore = "local in-memory measurement, not a CI threshold"]
fn saved_window_profile() {
    for (name, input) in [("stream_flow", full_capture()), ("exchange", full_trace())] {
        let raw = input.to_string();
        let once = || {
            drop(std::hint::black_box(
                diagnose(std::hint::black_box(&raw)).unwrap(),
            ))
        };
        once();
        let mut samples = [0; 21];
        for sample in &mut samples {
            let start = std::time::Instant::now();
            once();
            *sample = start.elapsed().as_nanos();
        }
        samples.sort_unstable();
        println!("{name} bytes={} median_ns={}", raw.len(), samples[10]);
    }
}
