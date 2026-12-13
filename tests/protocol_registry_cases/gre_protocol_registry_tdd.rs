use crate::support::tunnel::{gre_packet_fact, keyed_gre};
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
fn gre_registry_entries_resolve_to_packaged_paths() {
    assert_eq!(
        protocol_dsl_path("gre", Some("encap")),
        Some(protocol_fixture_path("gre/encap").to_string())
    );
    assert_eq!(
        protocol_dsl_path("gre-tunnel", None),
        Some(protocol_fixture_path("gre/encap").to_string())
    );
    assert_eq!(
        protocol_dsl_path("gre", Some("keep-alive")),
        Some(protocol_fixture_path("gre/keepalive").to_string())
    );
}

#[test]
fn gre_default_entry_is_encap_with_keepalive_available() {
    assert_eq!(protocol_default_entry("gre"), Some("encap".to_string()));

    let entries = protocol_entries("gre").expect("gre entries should resolve");
    assert!(entries.contains(&"encap".to_string()));
    assert!(entries.contains(&"keepalive".to_string()));
}

#[test]
fn gre_surface_exposes_tunnel_semantics() {
    let encap = protocol_surface("gre", "encap").expect("gre encap surface should exist");
    assert_eq!(encap.shelf.expect("encap shelf should exist").key, "tunnel");
    assert_eq!(
        encap
            .entry_semantics
            .expect("encap semantics should exist")
            .category,
        "tunnel-encapsulation-path"
    );

    let keepalive =
        protocol_surface("gre", "keepalive").expect("gre keepalive surface should exist");
    assert_eq!(
        keepalive
            .entry_semantics
            .expect("keepalive semantics should exist")
            .typical_signal,
        Some("empty GRE protocol type 0, bare or wrapped in GRE/IPv4".to_string())
    );
}

#[test]
fn gre_dsl_files_compile_into_expected_operations() {
    let encap = compile_file(&dsl_fixture_path("gre_encap_path.gewy")).unwrap();
    assert_eq!(encap.template.id, "gre_encap_path");
    assert_eq!(
        encap.template.program_model.as_ref().unwrap().operation,
        ProgramOperation::Custom("gre_encap".into())
    );

    let keepalive = compile_file(&dsl_fixture_path("gre_keepalive_path.gewy")).unwrap();
    assert_eq!(keepalive.template.id, "gre_keepalive_path");
    assert_eq!(
        keepalive.template.program_model.as_ref().unwrap().operation,
        ProgramOperation::Custom("gre_keepalive".into())
    );
}

#[test]
fn gre_encap_runtime_path_materializes_tunnel_stages() {
    let binding = compile_file(&dsl_fixture_path("gre_encap_path.gewy")).unwrap();
    let config = SessionConfig::for_binding(binding).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    session.ingest(gre_packet_fact(1, PacketDir::Egress, &keyed_gre()));
    session.ingest(gre_packet_fact(2, PacketDir::Ingress, &keyed_gre()));
    session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(60));

    let export = session.export_bundle();
    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom("gre_encap".into())
    );
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_encapsulated_packet"))
    );
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_encapsulated_packet"))
    );
}

#[test]
fn gre_keepalive_runtime_path_materializes_liveness_stages() {
    let binding = compile_file(&dsl_fixture_path("gre_keepalive_path.gewy")).unwrap();
    let config = SessionConfig::for_binding(binding).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    session.ingest(gre_packet_fact(1, PacketDir::Egress, &[0; 4]));
    session.ingest(gre_packet_fact(2, PacketDir::Ingress, &[0; 4]));
    session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(60));

    let export = session.export_bundle();
    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom("gre_keepalive".into())
    );
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_keepalive"))
    );
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_keepalive"))
    );
}
