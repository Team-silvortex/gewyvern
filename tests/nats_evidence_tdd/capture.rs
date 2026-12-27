use super::*;

#[test]
fn archived_message_shapes_do_not_yield_request_or_route_information() {
    let original = include_str!("../../docs/fixtures/gewyvern_nats_cli_linux_x86_64_20261207.json");
    let mixed = include_str!("../../docs/fixtures/gewyvern_nats_hmsg_linux_x86_64_20261207.json");
    let mut envelope = fixture(sample!("backend"));
    assert_eq!(
        envelope["connections"][0]["events"],
        fixture(mixed)["real_broker_events"]
    );
    for (archive, path, messages, headers) in [
        (original, "/checks/expected_broker_events", 2, 0),
        (mixed, "/real_broker_events", 4, 2),
    ] {
        // The archived frame arrays are real. Their containing campaign
        // reports are not captures. The socket and scope here are synthetic.
        assert!(diagnose(archive).is_err());
        let events = fixture(archive).pointer(path).unwrap().clone();
        envelope["connections"][0]["events"] = events.clone();
        envelope["summary"] = json!({"requests":"private","subject":"private","queue":"private"});
        let report = read(&envelope.to_string());
        assert_eq!(report.assessment, Assessment::Observed);
        assert_eq!(
            (report.totals.messages, report.totals.header_messages),
            (messages, headers)
        );
        assert_eq!(report.totals.empty_payloads, messages / 2);
        assert!(report.exchange_summary.is_none());
        assert_eq!(report.scope_sha256.as_ref().unwrap().len(), 64);
        assert!(!serde_json::to_string(&report).unwrap().contains("private"));
        for (i, observed) in report.observations[0].events.iter().enumerate() {
            let Event::Captured {
                event_index,
                message,
            } = observed
            else {
                panic!("unexpected links")
            };
            assert_eq!(i, *event_index);
            assert_eq!(json!(message), events[i]);
        }
    }
}

#[test]
fn incomplete_socket_keeps_other_rows_and_never_salvages_partial_events() {
    let mut v = fixture(sample!("backend"));
    let mut bad = v["connections"][0].clone();
    bad["events"] = json!([]);
    bad["socket_cookie"] = json!("2");
    v["connections"].as_array_mut().unwrap().push(bad);
    for outcome in [
        "partial_frame",
        "sequence_discontinuity",
        "malformed_frame",
        "unsupported_type",
        "limit_reached",
        "segment_budget_exhausted",
        "read_failure",
        "conflicting",
        "invalid_map_record",
    ] {
        v["connections"][1]["outcome"] = json!(outcome);
        v["incomplete"] = json!(false);
        assert!(matches!(
            diagnose(&v.to_string()),
            Err(InputError::InconsistentCoverage)
        ));
        v["incomplete"] = json!(true);
        let r = read(&v.to_string());
        assert_eq!(r.assessment, Assessment::Gaps);
        assert_eq!(r.gap_connection_indexes, [1]);
        assert_eq!(r.totals.messages, 4);
        let mut corrupt = v.clone();
        corrupt["connections"][1]["events"] = v["connections"][0]["events"].clone();
        assert!(matches!(
            diagnose(&corrupt.to_string()),
            Err(InputError::InvalidConnection(1))
        ));
    }
}

#[test]
fn zero_observations_and_counter_only_gaps_are_distinct() {
    let mut v = fixture(sample!("backend"));
    v["connections"][0]["events"] = json!([]);
    assert_eq!(read(&v.to_string()).assessment, Assessment::NoObservations);
    v["connections"][0]["server_payload_segments"] = json!(0);
    assert!(matches!(
        diagnose(&v.to_string()),
        Err(InputError::InvalidConnection(0))
    ));
    v["connections"][0]["outcome"] = json!("partial_frame");
    v["incomplete"] = json!(true);
    assert_eq!(read(&v.to_string()).assessment, Assessment::Gaps);
    v["incomplete"] = json!(false);
    v["connections"] = json!([]);
    assert_eq!(read(&v.to_string()).assessment, Assessment::NoObservations);
    v["counters"]["missing_cookie"] = json!(1);
    assert!(matches!(
        diagnose(&v.to_string()),
        Err(InputError::InconsistentCoverage)
    ));
    v["incomplete"] = json!(true);
    let report = read(&v.to_string());
    assert_eq!(report.assessment, Assessment::Gaps);
    assert!(report.gap_connection_indexes.is_empty());
}

#[test]
fn capture_body_and_header_bounds_match_the_native_renderer() {
    let mut v = fixture(sample!("backend"));
    for (event, ok) in [
        (json!({"type":"message","payload_bytes":1048576}), true),
        (
            json!({"type":"header_message","header_bytes":2047,"payload_bytes":1046529}),
            true,
        ),
        (
            json!({"type":"header_message","header_bytes":12,"payload_bytes":0}),
            true,
        ),
        (json!({"type":"message","payload_bytes":1048577}), false),
        (
            json!({"type":"header_message","header_bytes":2047,"payload_bytes":1046530}),
            false,
        ),
        (
            json!({"type":"header_message","header_bytes":11,"payload_bytes":0}),
            false,
        ),
        (
            json!({"type":"header_message","header_bytes":2048,"payload_bytes":0}),
            false,
        ),
        (
            json!({"type":"header_message","header_bytes":12,"payload_bytes":u32::MAX}),
            false,
        ),
        (
            json!({"type":"message","payload_bytes":0,"header_bytes":0}),
            false,
        ),
        (
            json!({"type":"header_message","payload_bytes":0,"header_bytes":16,"status":503}),
            false,
        ),
        (json!({"type":"message","payload_bytes":0,"sid":4}), false),
    ] {
        v["connections"][0]["events"] = json!([event]);
        assert_eq!(diagnose(&v.to_string()).is_ok(), ok, "{event:?}");
    }
}

#[test]
fn payload_lengths_above_u16_never_match_the_empty_message_rule() {
    let mut v = fixture(sample!("backend"));
    v["connections"][0]["events"] = json!([
        {"type":"message","payload_bytes":1048576},
        {"type":"header_message","header_bytes":12,"payload_bytes":65536},
        {"type":"header_message","header_bytes":12,"payload_bytes":0}
    ]);
    let report = read(&v.to_string());
    let totals = report.totals;
    assert_eq!((totals.messages, totals.header_messages), (3, 2));
    assert_eq!(totals.empty_payloads, 1);
    assert_eq!((totals.payload_bytes, totals.header_bytes), (1_114_112, 24));
    assert!(report.exchange_summary.is_none());
}

#[test]
fn capture_requires_consistent_scope_cookie_framing_and_limits() {
    let v = fixture(sample!("backend"));
    for (path, value) in [
        ("/scope", json!("ipv4_loopback_client_bidirectional")),
        ("/connections/0/socket_cookie", json!("0001")),
        ("/connections/0/local_port", json!(0)),
        ("/connections/0/server_payload_segments", json!(0)),
        ("/connections/0/outcome", json!("success")),
        (
            "/connections/0/events",
            json!(vec![v["connections"][0]["events"][0].clone(); 33]),
        ),
        ("/connections", json!(vec![v["connections"][0].clone(); 2])),
    ] {
        let mut bad = v.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(diagnose(&bad.to_string()).is_err(), "{path}");
    }
    let mut full = v.clone();
    let mut row = v["connections"][0].clone();
    row["events"] = json!(vec![json!({"type":"message","payload_bytes":1048576}); 32]);
    let mut sockets = Vec::new();
    for cookie in 1..=64 {
        row["socket_cookie"] = json!(cookie.to_string());
        sockets.push(row.clone());
    }
    full["connections"] = json!(sockets);
    let r = read(&full.to_string());
    assert_eq!(
        (r.connections, r.totals.messages, r.totals.payload_bytes),
        (64, 2048, 2_147_483_648)
    );
    row["socket_cookie"] = json!("65");
    full["connections"].as_array_mut().unwrap().push(row);
    assert!(diagnose(&full.to_string()).is_err());
}
