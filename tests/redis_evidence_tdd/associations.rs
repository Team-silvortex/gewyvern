use super::*;

#[test]
fn mixed_serial_and_batched_connections_only_attribute_verified_pairs() {
    let mut input = fixture(TIMING);
    input["connections"][1]["local_port"] = input["connections"][0]["local_port"].clone();
    let r = read(&input);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.replies.errors, 2);
    assert_eq!(r.batched_connection_indexes, [1]);
    let t = r.timing_summary.unwrap();
    assert_eq!(t.unavailable_by_reason["request_not_isolated"], 1);
    assert_eq!(t.unavailable_connection_indexes, [1]);
    assert_eq!(t.uncorrelated_replies, 3);
    assert_eq!(t.elapsed_ns.samples, 8);
    assert_eq!(t.elapsed_ns.error_replies, 1);
    assert_eq!(t.elapsed_ns.p50_ns, Some(300));
    assert_eq!(t.elapsed_ns.p95_ns, Some(8200));
    assert_eq!(t.elapsed_ns.p99_ns, Some(8200));
    let slow = t.elapsed_ns.slowest.unwrap();
    assert_eq!(
        (
            slow.connection_index,
            slow.reply_index,
            slow.request.command.as_str()
        ),
        (0, 4, "BLPOP")
    );
    let get = &t.by_command["GET"];
    assert_eq!(
        (get.samples, get.error_replies, get.p50_ns),
        (3, 1, Some(500))
    );
    assert!(get.slowest.as_ref().unwrap().error_reply);
    assert_eq!(get.slowest.as_ref().unwrap().reply_index, 2);
    assert_eq!(t.by_command["PING"].p50_ns, Some(0));
    for (i, reply) in r.observations[0].replies.iter().enumerate() {
        let saved = &input["connections"][0]["timing"]["samples"][i];
        let request = reply.request.as_ref().unwrap();
        assert_eq!(request.command, saved["command"]);
        assert_eq!(request.elapsed_ns, saved["elapsed_ns"]);
    }
    assert!(
        r.observations[1]
            .replies
            .iter()
            .all(|r| r.request.is_none())
    );
}

#[test]
fn global_loss_overrides_incidental_reasons_and_removes_every_timing() {
    let mut input = fixture(LOSS);
    let r = read(&input);
    let t = r.timing_summary.unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(t.unavailable_by_reason["capture_loss"], 2);
    assert_eq!(t.uncorrelated_replies, 11);
    assert_eq!((t.elapsed_ns.samples, t.elapsed_ns.p50_ns), (0, None));
    assert!(t.elapsed_ns.slowest.is_none() && t.by_command.is_empty());
    assert_eq!(r.replies.errors, 2);
    input["connections"][0]["timing"] = fixture(TIMING)["connections"][0]["timing"].take();
    reject(&input);
    let mut invalid = fixture(LOSS);
    invalid["connections"][1]["timing"]["reason"] = json!("request_not_isolated");
    reject(&invalid);
    invalid["counters"]["missing_cookie"] = json!(0);
    reject(&invalid);
}

#[test]
fn the_last_bad_sample_invalidates_the_whole_claim_not_just_that_sample() {
    for (pointer, bad) in [
        ("/timing/samples/7/reply_index", json!(6)),
        ("/timing/samples/7/reply_index", json!(8)),
        ("/timing/samples/7/command", json!("PING")),
        ("/timing/samples/7/command", json!("UNKNOWN")),
        ("/timing/samples/7/elapsed_ns", json!(u64::MAX)),
        ("/timing/samples/7/elapsed_ns", json!(-1)),
        ("/timing/samples/7", json!([7, "GET", 500])),
        (
            "/timing/samples/7",
            json!({"reply_index":7,"command":"GET","elapsed_ns":500,"key":"private"}),
        ),
        ("/timing/status", json!("unavailable")),
        ("/max_replies_per_segment", json!(2)),
        ("/timing/samples", json!([])),
    ] {
        let mut input = fixture(TIMING);
        *input["connections"][0].pointer_mut(pointer).unwrap() = bad;
        reject(&input);
    }
    let mut input = fixture(TIMING);
    let row = &mut input["connections"][0];
    row["timing"]["samples"]
        .as_array_mut()
        .unwrap()
        .push(json!({"reply_index":8,"command":"GET","elapsed_ns":0}));
    row["replies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"null_bulk"}));
    reject(&input);
    let mut input = fixture(TIMING);
    input["connections"][0]["timing"]["samples"]
        .as_array_mut()
        .unwrap()
        .pop();
    reject(&input);
    let mut input = fixture(TIMING);
    input["connections"][0]["timing"]["reason"] = json!("unmatched_frames");
    reject(&input);
}

#[test]
fn serial_command_matrix_includes_errors_but_not_array_children_as_replies() {
    let mut input = fixture(PARTIAL);
    for cmd in ["GET", "PING", "AUTH", "BLPOP", "BRPOP"] {
        for (shape, allowed) in [
            (json!({"type":"error"}), true),
            (
                json!({"type":"simple_string"}),
                matches!(cmd, "AUTH" | "PING"),
            ),
            (
                json!({"type":"bulk_string","bytes":0}),
                matches!(cmd, "GET" | "PING"),
            ),
            (json!({"type":"null_bulk"}), cmd == "GET"),
            (json!({"type":"integer"}), false),
            (
                json!({"type":"null_array"}),
                matches!(cmd, "BLPOP" | "BRPOP"),
            ),
            (
                json!({"type":"array","elements":2,"error_frames":0}),
                matches!(cmd, "BLPOP" | "BRPOP"),
            ),
            (json!({"type":"array","elements":2,"error_frames":1}), false),
            (json!({"type":"array","elements":2}), false),
            (json!({"type":"array","elements":0,"error_frames":0}), false),
        ] {
            input["connections"][2]["timing"]["samples"][0]["command"] = json!(cmd);
            input["connections"][2]["replies"][0] = shape.clone();
            assert_eq!(
                diagnose(&input.to_string()).is_ok(),
                allowed,
                "{cmd} {shape}"
            );
        }
    }
}

#[test]
fn unmeasured_does_not_imply_capture_loss_or_a_timeout() {
    for reason in [
        "unmatched_frames",
        "request_not_isolated",
        "unsupported_command",
        "sample_limit",
        "uncertain_stream",
        "unexpected_reply",
        "overlap_or_order",
    ] {
        let mut input = fixture(TIMING);
        input["connections"][0]["timing"] = json!({"status":"unavailable","reason":reason});
        let report = read(&input);
        assert_eq!(report.assessment, Assessment::Observed);
        assert_eq!(report.timing_summary.unwrap().uncorrelated_replies, 11);
        input["connections"][0]["timing"]["samples"] = json!([]);
        reject(&input);
    }
    for reason in ["private", "capture_loss", "missing_anchor"] {
        let mut input = fixture(TIMING);
        input["connections"][1]["timing"]["reason"] = json!(reason);
        reject(&input);
    }
}

#[test]
fn ties_use_source_order_even_when_socket_cookies_are_reordered() {
    let mut input = fixture(TIMING);
    let mut later = input["connections"][0].clone();
    later["socket_cookie"] = json!("101");
    input["connections"][1] = later;
    let t = read(&input).timing_summary.unwrap();
    assert_eq!(t.elapsed_ns.samples, 16);
    assert_eq!(t.elapsed_ns.slowest.unwrap().connection_index, 0);
    assert_eq!(
        t.by_command["GET"]
            .slowest
            .as_ref()
            .unwrap()
            .connection_index,
        0
    );
}

#[test]
fn disjoint_maps_may_hold_128_one_sided_rows_not_65_in_either_direction() {
    let mut input = fixture(PARTIAL);
    let mut rows = Vec::new();
    for i in 1..=128 {
        let timing = json!({"status":"unavailable","reason":"missing_anchor"});
        let mut row = json!({"socket_cookie":i.to_string(),"local_port":50000+i,
            "outcome":"missing_server_anchor","replies":[],"timing":timing});
        if i <= 64 {
            row["outcome"] = json!("framed");
            row["server_payload_segments"] = json!(0);
            row["max_replies_per_segment"] = json!(0);
        }
        rows.push(row);
    }
    input["connections"] = json!(rows);
    let result = read(&input);
    assert_eq!(result.gap_connection_indexes.len(), 128);
    assert_eq!(result.assessment, Assessment::Gaps);
    for (a, b) in [(0, 64), (64, 0)] {
        let mut unbalanced = input.clone();
        unbalanced["connections"][b] = rows[a].clone();
        unbalanced["connections"][b]["socket_cookie"] = json!("129");
        reject(&unbalanced);
    }
}

#[test]
fn internal_events_cannot_cross_from_a_reason_to_a_command_or_the_reverse() {
    for (pointer, symbol, bad_row) in [
        ("/connections/0/timing/samples/7/command", "summary", 0),
        (
            "/connections/0/timing/samples/7/command",
            "unmatched_frames",
            0,
        ),
        ("/connections/1/timing/reason", "GET", 1),
        ("/connections/1/timing/reason", "measured", 1),
        ("/connections/1/timing/reason", "finish", 1),
    ] {
        let mut input = fixture(TIMING);
        *input.pointer_mut(pointer).unwrap() = json!(symbol);
        assert_eq!(
            diagnose(&input.to_string()).unwrap_err(),
            InputError::InvalidTiming(bad_row)
        );
    }
}

#[test]
fn a_large_bulk_length_cannot_alias_the_zero_selector() {
    let mut input = fixture(TIMING);
    input["connections"][0]["replies"][1]["bytes"] = json!(65_536);
    let report = read(&input);
    assert_eq!(report.replies.zero_byte_bulk, 1);
    assert_eq!(report.replies.bulk_bytes, 65_536 + 17);
    assert_eq!(report.timing_summary.unwrap().elapsed_ns.samples, 8);
}
