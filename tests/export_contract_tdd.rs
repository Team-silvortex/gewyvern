mod support;

use gewyvern::export::{ExportBundle, ExportError, fact_from_json, fact_to_json};
use gewyvern::ledger::FactKind;
use support::{packet_fact, route_fact, run_handshake_session, tcp_state_fact};

#[test]
fn tcp_addresses_survive_fact_export_and_session_replay() {
    for (family, source, destination) in [
        (
            2,
            [127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            [192, 0, 2, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ),
        (
            10,
            [0x20, 1, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            [0x20, 1, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255],
        ),
    ] {
        let mut fact = tcp_state_fact(1, 42, 2, 1);
        let FactKind::TcpState(state) = &mut fact.kind else {
            unreachable!()
        };
        state.family = family;
        state.saddr = source;
        state.daddr = destination;
        assert_eq!(fact_from_json(&fact_to_json(&fact)).unwrap(), fact);
        let export = run_handshake_session(vec![fact]);
        let replay = ExportBundle::from_json(&export.to_json())
            .unwrap()
            .replay()
            .unwrap();
        assert_eq!(export.facts, replay.facts);
        assert_eq!(export.flows, replay.flows);
        assert_eq!(export.reasons, replay.reasons);
    }
}

#[test]
fn legacy_missing_tcp_addresses_remain_readable_but_invalid_addresses_are_rejected() {
    let fact = tcp_state_fact(1, 42, 2, 1);
    let mut value: serde_json::Value = serde_json::from_str(&fact_to_json(&fact)).unwrap();
    let kind = value["kind"].as_object_mut().unwrap();
    kind.remove("saddr");
    kind.remove("daddr");
    assert_eq!(fact_from_json(&value.to_string()).unwrap(), fact);
    for field in ["saddr", "daddr"] {
        for invalid in [
            serde_json::json!(null),
            serde_json::json!("127.0.0.1"),
            serde_json::json!(vec![0; 15]),
            serde_json::json!(vec![0; 17]),
            serde_json::json!(vec![-1; 16]),
            serde_json::json!(vec![256; 16]),
        ] {
            let mut bad = value.clone();
            bad["kind"][field] = invalid;
            assert!(
                fact_from_json(&bad.to_string()).is_err(),
                "accepted malformed {field}"
            );
        }
    }
}

#[test]
fn export_bundle_keeps_replay_critical_top_level_fields() {
    let export = run_handshake_session(vec![
        tcp_state_fact(1, 10, 1, 2),
        packet_fact(2, 10, 0x02),
        route_fact(3, 10, 2),
    ]);

    let json = export.to_json();
    assert!(json.contains("\"template_id\""));
    assert!(json.contains("\"fragment_inventory\""));
    assert!(json.contains("\"attach_plan\""));
    assert!(json.contains("\"attach_report\""));
    assert!(json.contains("\"binding_diagnostics\""));
    assert!(json.contains("\"window_profile\""));
    assert!(json.contains("\"reason_profile_id\""));
    assert!(json.contains("\"reason_profile\""));
    assert!(json.contains("\"facts\""));
    assert!(json.contains("\"flows\""));
    assert!(json.contains("\"program_flows\""));
    assert!(json.contains("\"reasons\""));
}

#[test]
fn bundle_decoder_checks_the_entire_document_and_preserves_row_errors() {
    let export = run_handshake_session(vec![
        tcp_state_fact(1, 20, 1, 2),
        packet_fact(2, 20, 0x02),
        route_fact(3, 20, 7),
    ]);
    let text = export.to_json();
    for invalid in [
        format!("{text} null"),
        text[..text.len() - 1].to_owned(),
        r#"{"facts":[null,null,"#.to_owned(),
        format!(
            r#"{{"facts":[null,{}0{}]}}"#,
            "[".repeat(256),
            "]".repeat(256)
        ),
        format!(r#"{{"facts":[{}0{}]}}"#, "[".repeat(256), "]".repeat(256)),
    ] {
        assert!(matches!(
            ExportBundle::from_json(&invalid),
            Err(ExportError::InvalidJson(_))
        ));
    }
    assert_eq!(
        ExportBundle::from_json("[]").unwrap_err(),
        ExportError::InvalidShape("expected object".into())
    );
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    for invalid in [
        serde_json::json!({}),
        serde_json::json!(null),
        serde_json::json!("rows"),
    ] {
        value["facts"] = invalid;
        assert_eq!(
            ExportBundle::from_json(&value.to_string()).unwrap_err(),
            ExportError::InvalidShape("expected array".into())
        );
    }
    value.as_object_mut().unwrap().remove("facts");
    assert_eq!(
        ExportBundle::from_json(&value.to_string()).unwrap_err(),
        ExportError::InvalidShape("missing facts".into())
    );
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    for bad in [
        serde_json::json!(true),
        serde_json::json!(1.5),
        serde_json::json!(u64::MAX),
    ] {
        value["facts"][2]["id"] = bad;
        let row = fact_from_json(&value["facts"][2].to_string()).unwrap_err();
        assert_eq!(
            ExportBundle::from_json(&value.to_string()).unwrap_err(),
            row
        );
    }
    value["facts"][0]["id"] = serde_json::json!(false);
    let first_error = fact_from_json(&value["facts"][0].to_string()).unwrap_err();
    value["facts"]
        .as_array_mut()
        .unwrap()
        .extend(std::iter::repeat_n(serde_json::Value::Null, 8192));
    assert_eq!(
        ExportBundle::from_json(&value.to_string()).unwrap_err(),
        first_error
    );
}

#[test]
fn canonical_bundle_preserves_escaped_text_and_incomplete_capture_evidence() {
    use gewyvern::live_capture::{CaptureSnapshot, CaptureState, KernelCounters};

    let mut export = run_handshake_session(Vec::new());
    assert!(!export.debug_summary.degraded);
    export.capture = Some(CaptureSnapshot {
        schema_version: 1,
        run_id: "offline".into(),
        cgroup: "/test/\"key\"\\dir\n\t\u{0}\u{1f}\u{7f}\u{85}\u{9f}\u{96ea}".into(),
        udp_port: 53,
        state: CaptureState::Stopped,
        kernel: KernelCounters {
            matched: 1,
            ring_dropped: 1,
            ..Default::default()
        },
        received: 0,
        retained: 0,
        userspace_dropped: 0,
        decode_rejected: 0,
        final_accounted: true,
        incomplete: true,
    });
    let encoded = export.to_json();
    assert!(encoded.contains(r#"/test/\"key\"\\dir\n\t\u0000\u001f\u007f\u0085\u009f"#));
    let decoded = ExportBundle::from_json(&encoded).unwrap();
    assert_eq!(decoded.to_json(), encoded);
    let replay = decoded.replay().unwrap();
    assert_eq!(replay.capture, export.capture);
    assert!(replay.debug_summary.degraded);

    // Compare the streaming writer to sorted compact JSON for ordinary text.
    export.capture.as_mut().unwrap().cgroup = "/test".into();
    let encoded = export.to_json();
    let sorted: std::collections::BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&encoded).unwrap();
    assert_eq!(serde_json::to_string(&sorted).unwrap(), encoded);
}

#[test]
fn export_bundle_roundtrip_preserves_replay_spine() {
    let export = run_handshake_session(vec![
        tcp_state_fact(1, 20, 1, 2),
        packet_fact(2, 20, 0x02),
        route_fact(3, 20, 7),
    ]);

    let replay = ExportBundle::from_json(&export.to_json())
        .unwrap()
        .replay()
        .unwrap();

    assert_eq!(export.template_id, replay.template_id);
    assert_eq!(export.fragment_inventory, replay.fragment_inventory);
    assert_eq!(export.window_profile, replay.window_profile);
    assert_eq!(export.reason_profile_id, replay.reason_profile_id);
    assert_eq!(export.reason_profile, replay.reason_profile);
    assert_eq!(export.facts, replay.facts);
    assert_eq!(export.flows, replay.flows);
    assert_eq!(export.reasons, replay.reasons);
}

#[test]
fn export_attach_descriptors_accept_runtime_owned_text() {
    let export = run_handshake_session(vec![
        tcp_state_fact(1, 30, 1, 2),
        packet_fact(2, 30, 0x02),
        route_fact(3, 30, 7),
    ]);
    let json = export
        .to_json()
        .replace("tcp_state_fragment", "runtime_custom_state_fragment")
        .replace("sock/inet_sock_set_state", "runtime/custom_tracepoint")
        .replace("sample_payload_offsets", "runtime_sample_offsets")
        .replace("\"events\"", "\"runtime_events\"");

    let decoded = ExportBundle::from_json(&json).expect("dynamic attach text must be owned");
    let state = decoded
        .attach_plan
        .fragments
        .iter()
        .find(|fragment| fragment.id == "runtime_custom_state_fragment")
        .expect("dynamic fragment id must survive decoding");

    assert_eq!(
        state.hookpoints[0].label(),
        "tracepoint:runtime/custom_tracepoint"
    );
    assert_eq!(state.maps[0].name, "runtime_events");
    assert!(decoded.attach_plan.fragments.iter().any(|fragment| {
        fragment
            .params
            .iter()
            .any(|param| param.key == "runtime_sample_offsets")
    }));
}
