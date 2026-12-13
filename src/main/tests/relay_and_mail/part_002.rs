use super::*;

const IMAP_SELECT_TARGET_NAME: &str = "scan:imap:select";

#[test]
fn summary_json_carries_imap_select_timeout_detail() {
    let binding = compile_file(&dsl_fixture_path("imap_select_path.gewy"))
        .expect("imap_select_path DSL should compile");
    let mut export = annotate_export_trust(
        export_from_test_facts(
            binding,
            vec![
                sock_lineage_fact_for_tests(1, 82928, 53050, "imap-client"),
                route_fact(
                    2,
                    SystemTime::UNIX_EPOCH + Duration::from_millis(20),
                    82928,
                    7,
                    SessionId(1),
                ),
                tcp_state_fact_with_ports_for_tests(3, 82928, 1, 2, 53050, 143),
                imap_header_for_tests(4, 82928, 53050, PacketDir::Ingress, b"* OK ready\r\n"),
                imap_header_for_tests(5, 82928, 53050, PacketDir::Egress, b"A001 LOGIN "),
                imap_header_for_tests(6, 82928, 53050, PacketDir::Ingress, b"A001 OK done\r\n"),
                imap_header_for_tests(7, 82928, 53050, PacketDir::Egress, b"A002 SELECT "),
            ],
        ),
        &Cli::from_args(["--demo".to_string(), "tcp".to_string()]).unwrap(),
    );
    let flow = export.program_flows[0].clone();
    push_synthetic_missing_stage_finding(
        &mut export,
        &flow,
        "imap_select_path",
        "mail_session",
        "receive_mailbox_selected",
        "receive_payload",
        "send_select->receive_mailbox_selected",
        "emit_payload->receive_payload",
        "transport_io",
        "synthetic missing imap select ok",
        "tcp_packet_meta_fragment",
        "missing_signal:packet_observed",
    );
    let json = summary_json(IMAP_SELECT_TARGET_NAME, &export);
    assert!(json.contains("\"primary_module_kind\":\"mail_session\""));
    assert!(json.contains("\"primary_failure_mode\":\"no_response\""));
    assert!(json.contains("\"primary_failure_detail\":\"request_sent_no_reply\""));
    assert!(json.contains("\"primary_failure_confidence\":\"medium\""));
    assert!(json.contains("\"primary_failure_basis\":\"missing_transition\""));
}
