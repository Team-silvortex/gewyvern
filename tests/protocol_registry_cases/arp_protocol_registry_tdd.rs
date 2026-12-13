use crate::support::control::arp_packet_fact;
use gewyvern::dsl::compile_file;
use gewyvern::flow::ProgramOperation;
use gewyvern::ledger::PacketDir;
use gewyvern::protocol_profiles::{
    protocol_default_entry, protocol_dsl_path, protocol_entries, protocol_surface,
};
use gewyvern::runtime::{RuntimeSession, SessionConfig};
use std::time::{Duration, SystemTime};

fn dsl_fixture_path(name: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("dsl")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn protocol_fixture_path(relative: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("protocols")
        .join(relative)
        .to_string_lossy()
        .into_owned()
}
#[test]
fn arp_registry_entries_resolve_to_packaged_paths() {
    assert_eq!(
        protocol_dsl_path("arp", Some("request")),
        Some(protocol_fixture_path("arp/request").to_string())
    );
    assert_eq!(
        protocol_dsl_path("arp-request", None),
        Some(protocol_fixture_path("arp/request").to_string())
    );
    assert_eq!(
        protocol_dsl_path("arp", Some("is-at")),
        Some(protocol_fixture_path("arp/reply").to_string())
    );
}

#[test]
fn arp_default_entry_is_request_with_reply_available() {
    assert_eq!(protocol_default_entry("arp"), Some("request".to_string()));

    let entries = protocol_entries("arp").expect("arp entries should resolve");
    assert!(entries.contains(&"request".to_string()));
    assert!(entries.contains(&"reply".to_string()));
}

#[test]
fn arp_surface_exposes_neighbor_resolution_semantics() {
    let request = protocol_surface("arp", "request").expect("arp request surface should exist");
    assert_eq!(
        request.shelf.expect("request shelf should exist").key,
        "request"
    );
    assert_eq!(
        request
            .entry_semantics
            .expect("request semantics should exist")
            .category,
        "neighbor-resolution-path"
    );

    let reply = protocol_surface("arp", "reply").expect("arp reply surface should exist");
    assert_eq!(reply.shelf.expect("reply shelf should exist").key, "reply");
    assert_eq!(
        reply
            .entry_semantics
            .expect("reply semantics should exist")
            .typical_signal,
        Some("ARP opcode 2 is-at".to_string())
    );
}

#[test]
fn arp_dsl_files_compile_into_expected_operations() {
    let request = compile_file(&dsl_fixture_path("arp_request_path.gewy")).unwrap();
    assert_eq!(request.template.id, "arp_request_path");
    assert_eq!(
        request.template.program_model.as_ref().unwrap().operation,
        ProgramOperation::Custom("arp_request".into())
    );

    let reply = compile_file(&dsl_fixture_path("arp_reply_path.gewy")).unwrap();
    assert_eq!(reply.template.id, "arp_reply_path");
    assert_eq!(
        reply.template.program_model.as_ref().unwrap().operation,
        ProgramOperation::Custom("arp_reply".into())
    );
}

#[test]
fn arp_request_runtime_path_materializes_who_has_stage() {
    let binding = compile_file(&dsl_fixture_path("arp_request_path.gewy")).unwrap();
    let config = SessionConfig::for_binding(binding).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    session.ingest(arp_packet_fact(1, PacketDir::Egress, 0x01));
    session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(60));

    let export = session.export_bundle();
    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom("arp_request".into())
    );
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_who_has"))
    );
}

#[test]
fn arp_reply_runtime_path_materializes_is_at_stage() {
    let binding = compile_file(&dsl_fixture_path("arp_reply_path.gewy")).unwrap();
    let config = SessionConfig::for_binding(binding).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    session.ingest(arp_packet_fact(1, PacketDir::Ingress, 0x02));
    session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(60));

    let export = session.export_bundle();
    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom("arp_reply".into())
    );
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_is_at"))
    );
}
