use super::*;

#[test]
fn every_frame_requires_its_exact_field_set_including_null_id_for_qos_zero() {
    let input = fixture(BACKEND);
    let fields = json!({
        "return_code":0, "session_present":false, "packet_id":1,
        "dup":false, "qos":1, "payload_bytes":1, "retain":false, "codes":[1]
    });
    let mut types = std::collections::BTreeSet::new();
    for (i, row) in input["connections"].as_array().unwrap().iter().enumerate() {
        for (j, event) in row["events"].as_array().unwrap().iter().enumerate() {
            types.insert(event["type"].as_str().unwrap());
            for field in fields.as_object().unwrap().keys() {
                let mut v = input.clone();
                let item = &mut v["connections"][i]["events"][j];
                if item.get(field).is_some() {
                    item.as_object_mut().unwrap().remove(field);
                } else {
                    item[field] = fields[field].clone();
                }
                reject(&v);
                let mut v = input.clone();
                let item = &mut v["connections"][i]["events"][j];
                if item.get(field) != Some(&Value::Null) {
                    item[field] = Value::Null;
                    reject(&v);
                }
            }
        }
    }
    assert_eq!(types.len(), 9);
}

#[test]
fn direction_and_frame_type_are_strings_and_json_escapes_are_equivalent() {
    let expected = json!(diagnose(RESUME).unwrap());
    let escaped = RESUME
        .replace("\"broker\"", "\"br\\u006fker\"")
        .replace("\"pubcomp\"", "\"pubc\\u006fmp\"");
    assert_eq!(json!(diagnose(&escaped).unwrap()), expected);
    // Serializing through Value also changes the order of named fields.
    assert_eq!(json!(read(&fixture(RESUME))), expected);
    for (key, bad) in [
        ("frame/type", json!({"puback":null})),
        ("frame/type", json!(0)),
        ("from", json!({"client":null})),
        ("from", json!(["client"])),
        ("from", Value::Null),
    ] {
        let mut v = fixture(RESUME);
        *v.pointer_mut(&format!("/connections/0/events/2/{key}"))
            .unwrap() = bad;
        assert!(
            diagnose(&v.to_string()).is_err(),
            "accepted unexpected shape: {}",
            v["connections"][0]["events"][2]
        );
    }
}

fn full_capture() -> Value {
    let mut v = fixture(BACKEND);
    let mut conn = v["connections"][0].take();
    let mut events = vec![conn["events"][0].take()];
    events.extend(vec![json!({
        "type":"publish","qos":0,"dup":false,"packet_id":null,"retain":false,"payload_bytes":1048573
    });31]);
    conn["events"] = Value::Array(events);
    v["connections"] = Value::Array(
        (1..=64)
            .map(|i| {
                conn["socket_cookie"] = json!(i.to_string());
                conn.clone()
            })
            .collect(),
    );
    v
}

fn full_trace() -> Value {
    let mut events = (1..=127)
        .map(|id| publish("client", 1, id, false))
        .collect::<Vec<_>>();
    events.extend((1..=127).rev().map(|id| control("broker", "puback", id)));
    events.push(json!({"from":"broker","frame":{"type":"pingresp"}}));
    trace((1..=64).map(|i| row(i, false, events.clone())).collect())
}

#[test]
fn full_windows_keep_interleaved_packet_ids_local_to_the_session() {
    let report = read(&full_capture());
    assert_eq!(report.totals.frames, 2048);
    assert_eq!(report.totals.publish_payload_bytes, 64 * 31 * 1048573);
    let r = read(&full_trace());
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.totals.frames, 16384);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.transactions.len(), s.completed_qos1, s.pending),
        (8128, 8128, 0)
    );
    assert_eq!(
        r.observations[63].events[254].transaction_index,
        Some(63 * 127)
    );
}

#[test]
fn a_single_extra_connection_event_or_byte_is_rejected() {
    for mut v in [full_capture(), full_trace()] {
        let mut last = v["connections"][63].clone();
        if last.get("socket_cookie").is_some() {
            last["socket_cookie"] = json!("65");
        } else {
            last["session_tag"] = json!(65);
        }
        v["connections"].as_array_mut().unwrap().push(last);
        reject(&v);
        v["connections"].as_array_mut().unwrap().pop();
        let events = v["connections"][63]["events"].as_array_mut().unwrap();
        events.push(events.last().unwrap().clone());
        reject(&v);
    }
    let mut raw = BACKEND.to_string();
    raw.push_str(&" ".repeat(MAX_REPORT_BYTES as usize - raw.len()));
    assert!(diagnose(&raw).is_ok());
    raw.push(' ');
    assert_eq!(diagnose(&raw).unwrap_err(), InputError::TooLarge);
}

#[test]
#[ignore = "explicit offline release measurement; no wall-clock CI threshold"]
fn saved_window_profile() {
    for (name, input, frames, completed) in [
        ("backend", full_capture(), 2048, None),
        ("trace", full_trace(), 16384, Some(8128)),
    ] {
        let text = input.to_string();
        let mut samples = Vec::new();
        for round in 0..22 {
            let start = std::time::Instant::now();
            let result = diagnose(std::hint::black_box(&text)).unwrap();
            assert_eq!(result.assessment, Assessment::Observed);
            assert_eq!(result.totals.frames, frames);
            assert_eq!(
                result.exchange_summary.as_ref().map(|s| s.completed_qos1),
                completed
            );
            drop(result);
            if round != 0 {
                samples.push(start.elapsed().as_nanos());
            }
        }
        samples.sort_unstable();
        eprintln!(
            "{name}: bytes={} frames={frames} median_ns={}",
            text.len(),
            samples[10]
        );
    }
}
