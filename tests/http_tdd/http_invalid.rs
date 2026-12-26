use super::*;

#[test]
fn schema_identity_and_collection_shape_are_checked_before_reporting() {
    let input = raw(TIMING);
    reject_edits(
        &input,
        &[
            ("/kind", json!("http11_response_sequence")),
            ("/schema_version", json!(2)),
            ("/remote_tcp_port", json!(0)),
            ("/scope", json!("ipv4_loopback_client_ingress")),
            ("/cgroup", json!("relative")),
            ("/connections/1/socket_cookie", json!("0853920002")),
            ("/connections/1/socket_cookie", json!("0")),
            ("/connections/1/socket_cookie", json!(853920002)),
            (
                "/connections/1/socket_cookie",
                input["connections"][0]["socket_cookie"].clone(),
            ),
            ("/connections/0/local_port", json!(0)),
            ("/connections/0/outcome", json!("not_http11")),
            ("/connections/0/open_state", json!([["idle"], 20])),
            ("/connections/0", json!([])),
            ("/connections/0/transactions/0", json!([])),
            ("/counters", json!([0, 0, 0, 0])),
            ("/incomplete", json!(true)),
        ],
    );
    assert!(diagnose(&TIMING.replacen('{', "{\"schema_version\":1,", 1)).is_err());
    assert!(
        diagnose(&TIMING.replace("\"status\": 201", "\"status\": 201, \"status\": 201")).is_err()
    );
    for bad in [
        "{}",
        "[]",
        TIMING.trim_end_matches(|c: char| c.is_whitespace() || c == '}'),
        &format!("{TIMING}{PREFIX}"),
        include_str!("../../docs/fixtures/dns-evidence-tcp-synthetic.json"),
    ] {
        assert!(diagnose(bad).is_err());
    }
    assert_eq!(
        diagnose(&" ".repeat(MAX_REPORT_BYTES as usize + 1)).unwrap_err(),
        InputError::TooLarge
    );
}

#[test]
fn prefix_nulls_and_sequence_boundaries_follow_their_separate_contracts() {
    reject_edits(
        &raw(PREFIX),
        &[
            ("/connections/0/status", json!(600)),
            ("/connections/0/status", Value::Null),
            ("/connections/1/status", json!(99)),
            ("/connections/2/status", json!(200)),
            ("/connections/0/prefix_segments", json!(0)),
        ],
    );
    let mut sequence = raw(SEQUENCE);
    reject_edits(
        &sequence,
        &[
            ("/connections/0/statuses", json!([])),
            ("/connections/0/statuses", json!([101, 200])),
            ("/connections/0/statuses", json!([200, 103])),
            ("/connections/1/statuses", json!([204])),
            ("/connections/2/statuses", json!([600])),
            ("/connections/0/statuses", json!(vec![200; 33])),
            ("/connections/2/outcome", json!("conflicting")),
            (
                "/connections/2/body_progress/chunk_remaining_bytes",
                json!(0),
            ),
            (
                "/connections/2/body_progress/observed_bytes",
                json!(16777213),
            ),
            (
                "/connections/2/body_progress/framing",
                json!("content_length"),
            ),
            ("/connections/2/body_progress/phase", json!("trailers")),
        ],
    );
    sequence["connections"][0]["statuses"] = json!(vec![200; 32]);
    assert_eq!(read(&sequence)["by_status"]["200"], 32);
    sequence["connections"][2]["body_progress"] =
        json!({"framing":"chunked","phase":"trailers","observed_bytes":16777216});
    assert_eq!(
        read(&sequence)["observations"][2]["body_progress"]["phase"],
        "trailers"
    );
    sequence["timing_window"] = json!({"mode":"rolling","frames_per_direction":8});
    reject(&sequence);
}

#[test]
fn malformed_or_inconsistent_telemetry_never_becomes_a_success() {
    reject_edits(
        &raw(TIMING),
        &[
            (
                "/connections/0/transactions/0/method",
                json!("GET /private-url"),
            ),
            (
                "/connections/0/transactions/0/interim_statuses",
                json!([103, 200]),
            ),
            (
                "/connections/0/transactions/0/interim_statuses",
                json!([101]),
            ),
            ("/connections/0/transactions/1/status", json!(103)),
            ("/connections/0/transactions/0/status", Value::Null),
            ("/connections/0/transactions/0/reuse_idle_ns", json!(0)),
            (
                "/connections/0/transactions/0/request_body_ns",
                json!(u64::MAX),
            ),
            ("/connections/0/transactions/0/final_ttfb_ns", Value::Null),
            ("/connections/0/transactions/2/response_body_ns", json!(1)),
            (
                "/connections/0/open_state/phases",
                json!(["awaiting_final"]),
            ),
            (
                "/connections/0/transactions/0/interim_statuses",
                json!(vec![103; 6]),
            ),
            ("/connections/0/repeated_request_segments", json!(0)),
        ],
    );
    let mut v = raw(ROLLING);
    reject_edits(
        &v,
        &[
            ("/connections/0/transactions/1/final_ttfb_ns", json!(0)),
            ("/connections/0/open_state/phases", json!(["idle"])),
            (
                "/connections/0/open_state/phases",
                json!(["response_body", "upload", "upload"]),
            ),
            ("/connections/0/pending_signal", json!("server_reset")),
            ("/connections/0/pending_signal", json!("timeout")),
            ("/connections/0/upload_progress/method", json!("private")),
            (
                "/connections/0/upload_progress/interim_statuses",
                json!([100]),
            ),
            ("/connections/0/body_progress/remaining_bytes", json!(0)),
            ("/connections/0/first_transaction_index", json!(u64::MAX)),
            ("/timing_window/frames_per_direction", json!(16)),
            ("/timing_window/mode", json!("private")),
        ],
    );
    for field in [
        "status",
        "reuse_idle_ns",
        "final_ttfb_ns",
        "response_headers_ns",
        "response_body_ns",
    ] {
        let mut edited = v.clone();
        edited["connections"][0]["transactions"][1]
            .as_object_mut()
            .unwrap()
            .remove(field);
        reject(&edited);
    }
    v.as_object_mut().unwrap().remove("timing_window");
    reject(&v);
    let mut v = raw(ROLLING);
    v["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("first_transaction_index");
    reject(&v);
}

#[test]
fn a_pending_request_cannot_be_skipped_by_a_final_interim_or_idle_interval() {
    let mut tx = pending();
    tx["reuse_idle_ns"] = Value::Null;
    let complete = raw(TIMING)["connections"][1]["transactions"][0].take();
    let mut v = with_rows(json!([connection("awaiting_final", json!([tx, complete]))]));
    reject(&v);
    v["connections"][0]["transactions"][1] = pending();
    reject(&v);
    v["connections"][0]["transactions"][1]["interim_statuses"] = json!([]);
    reject(&v);
    v["connections"][0]["transactions"][1]["reuse_idle_ns"] = Value::Null;
    let r = read(&v);
    assert_eq!(r["timing_summary"]["pending_requests"], 2);
    assert_eq!(r["timing_summary"]["completed_requests"], 0);
}

#[test]
fn per_direction_frame_counts_and_two_map_capacity_are_enforced() {
    let tx = raw(TIMING)["connections"][1]["transactions"][0].take();
    let mut v = with_rows(json!([connection(
        "limit_reached",
        json!(vec![tx.clone(); 8])
    )]));
    v["connections"][0]["frame_limit"] = json!({"per_direction":8,"request":true,"response":true});
    assert_eq!(read(&v)["timing_summary"]["completed_requests"], 8);
    v["connections"][0]["transactions"][0]["interim_statuses"] = json!([100]);
    reject(&v);
    v["connections"][0]["transactions"] = json!(vec![tx.clone(); 7]);
    reject(&v);
    v["connections"][0]["transactions"] = json!(vec![tx; 9]);
    v["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("frame_limit");
    reject(&v);
    let rows = (1..=128)
        .map(|n| {
            let mut r = connection("missing_direction", json!([]));
            r["socket_cookie"] = json!(n.to_string());
            r
        })
        .collect::<Vec<_>>();
    let mut v = with_rows(json!(rows));
    assert_eq!(read(&v)["by_outcome"]["missing_direction"], 128);
    v["connections"][0]["outcome"] = json!("no_request");
    reject(&v);
    v["connections"].as_array_mut().unwrap().pop();
    assert_eq!(read(&v)["connections"], 127);
    let mut input = raw(PREFIX);
    input["connections"] = json!(
        (1..=65)
            .map(|n| {
                let mut r = raw(PREFIX)["connections"][0].take();
                r["socket_cookie"] = json!(n.to_string());
                r
            })
            .collect::<Vec<_>>()
    );
    reject(&input);
    input["connections"].as_array_mut().unwrap().pop();
    assert_eq!(read(&input)["verified_prefixes"], 64);
}

#[test]
fn nothing_from_unknown_fields_claims_or_raw_socket_metadata_is_forwarded() {
    for s in [PREFIX, SEQUENCE, TIMING, ROLLING] {
        let mut v = raw(s);
        v["untrusted"] = json!({"reason":"private-test-value"});
        v["timing_summary"] = json!({"method":"private-test-value"});
        let output = read(&v).to_string();
        for forbidden in [
            "socket_cookie",
            "local_port",
            "synthetic-private",
            "853920001",
            "private-test-value",
        ] {
            assert!(!output.contains(forbidden), "leaked {forbidden}");
        }
    }
}
