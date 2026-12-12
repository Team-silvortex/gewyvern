use crate::support::{
    packet_fact_with_dir_and_payload_bytes, route_fact, tcp_state_fact_with_ports,
};
use gewyvern::dsl::compile_file;
use gewyvern::export::ExportBundle;
use gewyvern::flow::ProgramOperation;
use gewyvern::ledger::PacketDir;
use gewyvern::runtime::{RuntimeSession, SessionConfig};
use std::time::{Duration, SystemTime};

fn dsl_fixture_path(name: &str) -> String {
    // Cargo may reuse this test binary across checkouts sharing a target directory.
    let root =
        std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    std::path::PathBuf::from(root)
        .join("dsl")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

#[test]
fn mqtt_connect_recognizes_new_and_resumed_sessions_without_accepting_refusal() {
    for payload in [&[32, 2, 0, 0][..], &[32, 2, 1, 0]] {
        let export = run_mqtt_path("mqtt_connect_path.gewy", &[(PacketDir::Ingress, payload)]);
        assert_stage(&export, "receive_connack");
        let replayed = ExportBundle::from_json(&export.to_json()).unwrap();
        assert_eq!(replayed.program_flows, export.program_flows);
        assert_eq!(replayed.reasons, export.reasons);
    }
    for payload in [
        &[32, 2, 0, 1][..],
        &[32, 2, 0, 2],
        &[32, 2, 1, 5],
        &[32, 2, 2, 0],
        &[33, 2, 0, 0],
        &[32, 3, 0, 0],
        &[32, 2, 1],
    ] {
        let export = run_mqtt_path("mqtt_connect_path.gewy", &[(PacketDir::Ingress, payload)]);
        assert!(
            !export
                .program_flows
                .iter()
                .flat_map(|flow| &flow.stages)
                .any(|stage| stage.phase.as_deref() == Some("receive_connack")),
            "{payload:?}"
        );
    }
}

#[test]
fn mqtt_publish_runtime_path_materializes_publish_and_puback_stages() {
    let export = run_mqtt_path(
        "mqtt_publish_path.gewy",
        &[
            (PacketDir::Egress, &[0x30, 0x00][..]),
            (PacketDir::Ingress, &[0x40, 0x02, 0x00, 0x07][..]),
        ],
    );

    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom("mqtt_publish".into())
    );
    assert_stage(&export, "connect");
    assert_stage(&export, "establish");
    assert_stage(&export, "send_publish");
    assert_stage(&export, "receive_puback");

    let ir = protocol_ir(&export, "mqtt_publish");
    assert_eq!(ir.protocol, "mqtt");
    assert_eq!(ir.entry, "publish");
    assert_eq!(ir.shelf_key.as_deref(), Some("publish"));
    assert_eq!(ir.cluster_key.as_deref(), Some("cache-queue-stream"));
    assert_eq!(
        ir.semantics_category.as_deref(),
        Some("message-publish-path")
    );
}

#[test]
fn mqtt_subscribe_runtime_path_materializes_subscribe_and_suback_stages() {
    let export = run_mqtt_path(
        "mqtt_subscribe_path.gewy",
        &[
            (PacketDir::Egress, &[0x82, 0x00][..]),
            (PacketDir::Ingress, &[0x90, 0x00][..]),
        ],
    );

    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom("mqtt_subscribe".into())
    );
    assert_stage(&export, "send_subscribe");
    assert_stage(&export, "receive_suback");

    let ir = protocol_ir(&export, "mqtt_subscribe");
    assert_eq!(ir.protocol, "mqtt");
    assert_eq!(ir.entry, "subscribe");
    assert_eq!(ir.shelf_key.as_deref(), Some("subscribe"));
    assert_eq!(
        ir.semantics_category.as_deref(),
        Some("message-subscribe-path")
    );
}

#[test]
fn mqtt_qos2_pubcomp_runtime_path_materializes_full_ack_ladder() {
    let export = run_mqtt_path(
        "mqtt_pubcomp_path.gewy",
        &[
            (PacketDir::Ingress, &[0x50, 0x02][..]),
            (PacketDir::Egress, &[0x62, 0x02][..]),
            (PacketDir::Ingress, &[0x70, 0x02][..]),
        ],
    );

    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom("mqtt_pubcomp".into())
    );
    assert_stage(&export, "receive_pubrec");
    assert_stage(&export, "send_pubrel");
    assert_stage(&export, "receive_pubcomp");

    let ir = protocol_ir(&export, "mqtt_pubcomp");
    assert_eq!(ir.protocol, "mqtt");
    assert_eq!(ir.entry, "pubcomp");
    assert_eq!(ir.shelf_key.as_deref(), Some("qos2-teardown"));
    assert_eq!(
        ir.semantics_category.as_deref(),
        Some("qos2-continuation-path")
    );

    let replayed = ExportBundle::from_json(&export.to_json()).expect("export json should replay");
    assert_eq!(replayed.protocol_ir, export.protocol_ir);
}

#[test]
fn mqtt_puback_candidates_allow_different_identifiers_but_require_the_header() {
    for id in [1u16, 7, 256, 65535] {
        let [high, low] = id.to_be_bytes();
        let export = run_mqtt_path(
            "mqtt_publish_path.gewy",
            &[(PacketDir::Ingress, &[64, 2, high, low])],
        );
        assert_stage(&export, "receive_puback");
    }
    for payload in [
        &[64][..],
        &[64, 2],
        &[64, 2, 0],
        &[65, 2, 0, 7],
        &[64, 3, 0, 7],
        &[80, 2, 0, 7],
    ] {
        let export = run_mqtt_path("mqtt_publish_path.gewy", &[(PacketDir::Ingress, payload)]);
        assert!(
            !export
                .program_flows
                .iter()
                .flat_map(|flow| &flow.stages)
                .any(|stage| stage.phase.as_deref() == Some("receive_puback")),
            "{payload:?}"
        );
    }
}

fn run_mqtt_path(name: &str, packets: &[(PacketDir, &[u8])]) -> gewyvern::export::ExportBundle {
    run_mqtt_binding(compile_file(&dsl_fixture_path(name)).unwrap(), packets)
}

fn run_mqtt_binding(
    binding: gewyvern::template::TemplateBinding,
    packets: &[(PacketDir, &[u8])],
) -> ExportBundle {
    let config = SessionConfig::for_binding(binding).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    let cookie = 0x6d71;
    session.ingest(route_fact(1, cookie, 2));
    session.ingest(tcp_state_fact_with_ports(2, cookie, 1, 2, 45000, 1883));
    session.ingest(tcp_state_fact_with_ports(3, cookie, 2, 3, 45000, 1883));

    for (index, (dir, payload)) in packets.iter().enumerate() {
        let payload_bytes = payload
            .iter()
            .enumerate()
            .map(|(offset, value)| (offset as u16, *value))
            .collect::<Vec<_>>();
        session.ingest(packet_fact_with_dir_and_payload_bytes(
            4 + index as u64,
            cookie,
            0x18,
            *dir,
            Some(45000),
            Some(1883),
            &payload_bytes,
        ));
    }

    session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(120));
    session.export_bundle()
}

#[test]
fn predicate_fingerprint_tracks_the_ack_byte_that_analysis_v1_summarizes_away() {
    use gewyvern::{
        dsl::compile_str,
        gewyc::{compile_ir_report_str, rule_predicates},
    };
    let ack = include_str!("../../dsl/mqtt_publish_path.gewy");
    let rec = ack.replace("byte0_mask:0xff:0x40", "byte0_mask:0xff:0x50");
    let left = compile_ir_report_str(ack).unwrap();
    let right = compile_ir_report_str(&rec).unwrap();
    assert_eq!(left.fingerprint(), right.fingerprint());
    assert_eq!(
        gewylang_ir::encode_analysis_ir_json(&left).unwrap(),
        gewylang_ir::encode_analysis_ir_json(&right).unwrap()
    );
    let original = compile_str(ack).unwrap();
    let changed = compile_str(&rec).unwrap();
    assert_ne!(
        rule_predicates(&original).fingerprint().unwrap(),
        rule_predicates(&changed).fingerprint().unwrap()
    );
    for (binding, expected) in [(original, 0x40), (changed, 0x50)] {
        for byte in [0x40, 0x50] {
            let report =
                run_mqtt_binding(binding.clone(), &[(PacketDir::Ingress, &[byte, 2, 0, 7])]);
            let matched = report
                .program_flows
                .iter()
                .flat_map(|f| &f.stages)
                .any(|s| s.phase.as_deref() == Some("receive_puback"));
            assert_eq!(matched, byte == expected);
        }
    }
}

#[test]
fn predicate_fingerprint_tracks_masks_sequence_contents_and_model_role() {
    use gewyvern::{
        dsl::compile_str,
        gewyc::{compile_ir_report_str, rule_predicates},
    };
    let source = include_str!("../../dsl/mqtt_publish_path.gewy");
    let fp = |s: &str| {
        rule_predicates(&compile_str(s).unwrap())
            .fingerprint()
            .unwrap()
    };
    let base = fp(source);
    let needle = "byte_at:1:0xff:0x02";
    let change = "byte_at:1:0x0f:0x02";
    let program_only = source.replacen(needle, change, 1);
    let reason_only = source
        .replacen(needle, "@keep@", 1)
        .replace(needle, change)
        .replace("@keep@", needle);
    for text in [&program_only, &reason_only] {
        assert_ne!(fp(text), base);
        assert_eq!(
            compile_ir_report_str(text).unwrap(),
            compile_ir_report_str(source).unwrap()
        );
    }
    assert_ne!(fp(&program_only), fp(&reason_only));
    let seq = source.replace(needle, "bytes_at:1:0x02,0x00");
    let other = seq.replace("bytes_at:1:0x02,0x00", "bytes_at:1:0x02,0x01");
    assert_ne!(fp(&seq), fp(&other));
    assert_eq!(
        compile_ir_report_str(&seq).unwrap(),
        compile_ir_report_str(&other).unwrap()
    );
    assert_eq!(fp(&source.replace("0xff:0x40", "255:64")), base);
}

fn assert_stage(export: &gewyvern::export::ExportBundle, phase: &str) {
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some(phase)),
        "missing stage {phase}"
    );
}

fn protocol_ir<'a>(
    export: &'a gewyvern::export::ExportBundle,
    operation: &str,
) -> &'a gewyvern::export::ProtocolIr {
    export
        .protocol_ir
        .iter()
        .find(|item| item.operation == operation)
        .expect("protocol IR should materialize")
}
