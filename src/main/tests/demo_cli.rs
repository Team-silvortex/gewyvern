use super::{
    Cli, IngestMode, ReportFormat, collect_cli_outputs, dsl_fixture_path, list_entries_json,
    list_entries_text, list_protocols_json, list_protocols_text, protocol_dsl_path,
    protocol_fixture_path, run_binding_demo, scan_targets_for_cli,
};
use crate::helpers::scan_targets_from_set_file;
use crate::serve_runtime::SOCKET_SESSION_TARGET_NAME;
use gewyvern::dsl::compile_file;
use gewyvern::flow::ProgramOperation;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn package_guidance_checks_match_the_synthetic_summaries() {
    // Match the exact packaged CLI assertions without running Docker or a shell.
    let gate = include_str!("../../validation_harness/container_packaging.rs");
    for (protocol, entry, output) in [
        ("radius", "access", "radius"),
        ("kerberos", "as", "kerberos"),
        ("https", "connect", "path-https-connect"),
    ] {
        let args = [
            "--protocol",
            protocol,
            "--entry",
            entry,
            "--json",
            "--summary-only",
        ];
        let cli = Cli::from_args(args.map(str::to_owned)).unwrap();
        let outputs =
            collect_cli_outputs(&cli, SystemTime::UNIX_EPOCH, &[], crate::UiLocale::detect())
                .unwrap();
        let [(name, bundle)] = outputs.as_slice() else {
            panic!("expected one summary for {protocol}/{entry}");
        };
        let summary: serde_json::Value =
            serde_json::from_str(&super::summary_json(name, bundle)).unwrap();
        assert_eq!(summary["ingest_trust_mode"], "synthetic-demo");
        let file = format!("/tmp/{output}.json");
        assert!(gate.contains(&format!("gewyvern {} >{file}", args.join(" "))));
        for key in [
            "primary_module_kind",
            "operator_guidance_action",
            "ingest_trust_mode",
            "primary_failure_basis",
            "operator_guidance_reason",
        ] {
            let value = summary[key].as_str().unwrap();
            let expected = format!(r#"expect_contains {file} '"{key}":"{value}"'"#);
            assert!(gate.lines().any(|line| line == expected), "{expected}");
        }
    }
}

#[test]
fn registered_udp_demos_exercise_the_declared_transaction_keys() {
    for (protocol, entries) in [
        ("coap", &["get", "post", "put", "delete"][..]),
        ("sip", &["register", "invite", "bye"]),
        ("ssdp", &["discovery"]),
        ("tftp", &["read", "write", "error"]),
        ("radius", &["access", "denied", "challenge"]),
        ("kerberos", &["as", "tgs", "as-error"]),
    ] {
        for &entry in entries {
            let path = protocol_dsl_path(protocol, Some(entry)).unwrap();
            let binding = compile_file(&path).unwrap();
            let name = format!("{protocol}_{}_path.gewy", entry.replace('-', "_"));
            let standalone = compile_file(&dsl_fixture_path(&name)).unwrap();
            assert_eq!(
                binding.template.program_model, standalone.template.program_model,
                "{name}"
            );
            let model = binding.template.program_model.as_ref().unwrap();
            assert!(
                matches!(
                    &model.completion,
                    Some(gewylang_contract::Completion::Transaction(plan)) if !plan.key().is_empty()
                ),
                "{name}"
            );
            let timed = model.timeout_ms.is_some();
            let bundle = run_binding_demo(binding);
            assert_eq!(bundle.protocol_ir.len(), 1, "{name}");
            assert_eq!(bundle.protocol_ir[0].protocol, protocol, "{name}");
            assert_eq!(bundle.protocol_ir[0].entry, entry, "{name}");
            assert_eq!(bundle.program_timing.is_some(), timed, "{name}");
            if let Some(t) = bundle.program_timing {
                assert!(t.completed > 0 && !t.truncated && t.pending == 0, "{name}");
            }
        }
    }
}

#[test]
fn reply_demos_render_terminal_timing_in_text_and_summary_json() {
    for (protocol, entry, pair, p50, p95, completed, consumed) in [
        (
            "radius",
            "access",
            "access_request->access_accept",
            10,
            10,
            2,
            3,
        ),
        (
            "radius",
            "denied",
            "access_request->access_reject",
            30,
            30,
            1,
            4,
        ),
        (
            "radius",
            "challenge",
            "access_request->access_challenge",
            10,
            50,
            2,
            3,
        ),
        ("kerberos", "as", "as_request->as_reply", 10, 10, 1, 3),
        ("kerberos", "tgs", "tgs_request->tgs_reply", 10, 10, 1, 3),
        ("kerberos", "as-error", "as_request->error", 10, 10, 1, 3),
    ] {
        let path = protocol_dsl_path(protocol, Some(entry)).unwrap();
        let bundle = run_binding_demo(compile_file(&path).unwrap());
        let line = super::summary_line(entry, &bundle);
        assert!(
            line.contains(&format!("consumed={consumed} consumed_late=0")),
            "{line}"
        );
        assert!(
            line.contains(&format!(
                "{pair}(complete observed={completed} late=0 timeout_ms=1000 p50={p50}ms p95={p95}ms p99={p95}ms)"
            )),
            "{line}"
        );
        let summary: serde_json::Value =
            serde_json::from_str(&super::summary_json(entry, &bundle)).unwrap();
        assert_eq!(
            summary["program_timing"],
            serde_json::to_value(&bundle.program_timing).unwrap()
        );
        assert!(summary["program_timing"]["total"].is_null());
        assert!(summary.get("facts").is_none());
        let t = bundle.program_timing.unwrap();
        assert_eq!((t.completed, t.ambiguous, t.pending), (completed, 0, 0));
        let replies = t.replies.unwrap();
        assert!(line.contains("percentiles=per_terminal"));
        if protocol == "radius" {
            assert!(line.contains("follow=access_challenge->access_request(linked=2 max_rounds=3 ambiguous=0 truncated=false"));
            let f = replies.follow.unwrap();
            assert!(
                line.contains("chains(completed=1 open=0 partial=0 gap_p50=10ms"),
                "{line}"
            );
            assert!(
                line.contains("access_accept(observed=1 end_to_end_p50=90ms"),
                "{line}"
            );
            assert!(line.contains("wait_total_p50=20ms"), "{line}");
            let chains = f.chains.unwrap();
            assert_eq!(chains.wait.unwrap().samples, 2);
            assert_eq!(chains.terminals.len(), 1);
            assert_eq!(chains.terminals["access_accept"].observed, 1);
            assert_eq!(
                (f.outcomes["access_challenge"], f.outcomes["access_accept"]),
                (1, 1)
            );
        } else {
            assert!(replies.follow.is_none());
        }
    }
}

#[test]
fn radius_chain_assertions_demo_reports_equality_and_budget_failures() {
    let src = include_str!("../../../docs/examples/radius-chain-assertions.gewy");
    let run = |src: &str| {
        let bundle = run_binding_demo(gewyvern::dsl::compile_str(src).unwrap());
        assert!(bundle.program_timing.as_ref().unwrap().valid());
        super::summary_line("radius", &bundle)
    };
    let line = run(src);
    assert!(
        line.contains("assertions(verdict=pass passed=1 failed=0"),
        "{line}"
    );
    assert!(line.contains("path=3:access_accept(matched=1)"));
    assert!(line.contains(
        "total_ms=90 total_exceeded=0 wait_ms=20 wait_exceeded=0 gap_ms=10 gap_exceeded=0"
    ));
    let line = run(&src.replace("90, wait_ms: 20, gap_ms: 10", "89, wait_ms: 19, gap_ms: 9"));
    assert!(
        line.contains("assertions(verdict=fail passed=0 failed=1"),
        "{line}"
    );
    assert!(line.contains(
        "total_ms=89 total_exceeded=1 wait_ms=19 wait_exceeded=1 gap_ms=9 gap_exceeded=1"
    ));
}

#[test]
fn radius_chain_limits_demo_preserves_results_and_reports_the_first_breach() {
    let source = include_str!("../../../docs/examples/radius-chain-limits.gewy");
    let bundle = run_binding_demo(gewyvern::dsl::compile_str(source).unwrap());
    let line = super::summary_line("radius", &bundle);
    assert!(
        line.contains(
            "policy(pending=0 timed_out=0 late=1 over_limit=1 timeout_ms=75 max_rounds=2"
        ),
        "{line}"
    );
    assert!(
        line.contains("round=3:await_request(late=1 timed_out=0)"),
        "{line}"
    );
    let t = bundle.program_timing.unwrap();
    assert_eq!((t.completed, t.late, t.timed_out), (2, 0, 0));
    let chains = t.replies.unwrap().follow.unwrap().chains.unwrap();
    assert_eq!(
        chains.terminals["access_accept"]
            .total
            .as_ref()
            .unwrap()
            .p50_ns,
        90_000_000
    );
}

#[test]
fn reply_demo_override_classifies_a_late_reject_without_changing_access() {
    let src = include_str!("../../../protocols/radius/access/main.gewy").replace(
        ":access_reject, :consume",
        ":access_reject, :consume, timeout_ms: 25",
    );
    let bundle = run_binding_demo(gewyvern::dsl::compile_str(&src).unwrap());
    let line = super::summary_line("radius", &bundle);
    assert!(line.contains("program_timing=[completed=2 late=0"));
    assert!(line.contains("consumed=3 consumed_late=1"));
    assert!(line.contains("access_reject(consume observed=1 late=1 timeout_ms=25 p50=30ms"));
}

#[test]
fn coap_packages_time_interleaved_exchanges_on_the_registered_cli_path() {
    for (entry, phase) in [
        ("get", "receive_response"),
        ("post", "receive_created"),
        ("put", "receive_changed"),
        ("delete", "receive_deleted"),
    ] {
        let path = protocol_dsl_path("coap", Some(entry)).unwrap();
        let binding = compile_file(&path).unwrap();
        let bundle = run_binding_demo(binding);
        assert_eq!(bundle.debug_summary.accepted_facts, 4, "{entry}");
        assert_eq!(bundle.protocol_ir.len(), 1, "{entry}");
        assert_eq!(bundle.protocol_ir[0].entry, entry);
        let line = super::summary_line(entry, &bundle);
        assert!(line.contains("program_timing=[completed=2"));
        assert!(line.contains("p50=10ms p95=30ms p99=30ms"));
        let summary: serde_json::Value =
            serde_json::from_str(&super::summary_json(entry, &bundle)).unwrap();
        assert_eq!(
            summary["program_timing"],
            serde_json::to_value(&bundle.program_timing).unwrap()
        );
        assert!(summary.get("facts").is_none());
        let t = bundle.program_timing.unwrap();
        assert_eq!((t.completed, t.coalesced, t.pending), (2, 0, 0));
        assert_eq!(t.transitions[0].from, "send_request");
        assert_eq!(t.transitions[0].to, phase);
        let d = t.total.unwrap();
        assert_eq!(
            (d.p50_ns, d.p95_ns, d.p99_ns),
            (10_000_000, 30_000_000, 30_000_000)
        );
    }
}

#[test]
fn coap_partition_demo_keeps_two_paths_on_one_socket() {
    let source = include_str!("../../../docs/examples/coap-partition.gewy");
    let bundle = run_binding_demo(gewyvern::dsl::compile_str(source).unwrap());
    assert_eq!(bundle.debug_summary.accepted_facts, 4);
    assert_eq!(bundle.program_flows.len(), 1);
    let paths = bundle.program_flows[0].branch_outcomes();
    assert_eq!(paths.len(), 2);
    assert_eq!(paths[0].stages, [1, 2]);
    assert_eq!(paths[1].stages, [0, 3]);
    let line = super::summary_line("coap", &bundle);
    assert!(line.contains("percentiles=per_terminal"));
    assert!(!line.contains(" p50="));
    assert_eq!(bundle.program_timing.unwrap().completed, 2);
    assert_eq!(bundle.protocol_ir.len(), 1);
}

#[test]
fn http_request_demo_produces_healthy_cross_transport_path() {
    let binding = compile_file(&dsl_fixture_path("http_request_path.gewy"))
        .expect("http_request_path DSL should compile");
    let bundle = run_binding_demo(binding);
    assert!(!super::summary_line("http", &bundle).contains("program_timing="));
    assert!(!super::summary_json("http", &bundle).contains("program_timing"));
    assert_eq!(bundle.debug_summary.accepted_facts, 6);
    assert_eq!(bundle.program_findings.len(), 0);
    assert_eq!(bundle.module_findings.len(), 0);
    assert_eq!(bundle.program_flows.len(), 1);
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_request"))
    );
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_response"))
    );
    assert_eq!(
        bundle.program_flows[0].operation,
        ProgramOperation::Custom("http_request".into())
    );
}

#[test]
fn tls_client_demo_produces_healthy_packet_phase() {
    let binding = compile_file(&dsl_fixture_path("tls_client_path.gewy"))
        .expect("tls_client_path DSL should compile");
    let bundle = run_binding_demo(binding);
    assert_eq!(bundle.program_findings.len(), 0);
    assert_eq!(bundle.module_findings.len(), 0);
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_client_hello"))
    );
    assert_eq!(
        bundle.program_flows[0].operation,
        ProgramOperation::Custom("tls_client".into())
    );
}

#[test]
fn http_server_response_demo_produces_healthy_server_path() {
    let binding = compile_file(&dsl_fixture_path("http_server_response_path.gewy"))
        .expect("http_server_response_path DSL should compile");
    let bundle = run_binding_demo(binding);
    assert_eq!(bundle.program_findings.len(), 0);
    assert_eq!(bundle.module_findings.len(), 0);
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_request"))
    );
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_response"))
    );
    assert_eq!(
        bundle.program_flows[0].operation,
        ProgramOperation::Custom("http_server_response".into())
    );
}

#[test]
fn http3_request_demo_produces_healthy_quic_path() {
    let binding = compile_file(&dsl_fixture_path("http3_request_path.gewy"))
        .expect("http3_request_path DSL should compile");
    let bundle = run_binding_demo(binding);
    assert_eq!(bundle.protocol_ir.len(), 1);
    assert_eq!(bundle.protocol_ir[0].entry, "request");
    assert_eq!(bundle.program_findings.len(), 0);
    assert_eq!(bundle.module_findings.len(), 0);
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_request_stream"))
    );
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_response_stream"))
    );
    assert_eq!(
        bundle.program_flows[0].operation,
        ProgramOperation::Custom("http3_request".into())
    );
}

#[test]
fn http3_server_response_demo_produces_healthy_quic_server_path() {
    let binding = compile_file(&dsl_fixture_path("http3_server_response_path.gewy"))
        .expect("http3_server_response_path DSL should compile");
    let bundle = run_binding_demo(binding);
    assert_eq!(bundle.protocol_ir.len(), 1);
    assert_eq!(bundle.protocol_ir[0].entry, "server");
    assert_eq!(bundle.program_findings.len(), 0);
    assert_eq!(bundle.module_findings.len(), 0);
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_request_stream"))
    );
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_response_stream"))
    );
    assert_eq!(
        bundle.program_flows[0].operation,
        ProgramOperation::Custom("http3_server_response".into())
    );
}

#[test]
fn hy2_auth_demo_produces_healthy_quic_auth_path() {
    let binding = compile_file(&dsl_fixture_path("hy2_auth_path.gewy"))
        .expect("hy2_auth_path DSL should compile");
    let bundle = run_binding_demo(binding);
    assert_eq!(bundle.protocol_ir.len(), 1);
    assert_eq!(bundle.protocol_ir[0].entry, "auth");
    assert_eq!(bundle.program_findings.len(), 0);
    assert_eq!(bundle.module_findings.len(), 0);
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_auth_request_stream"))
    );
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_auth_ok_stream"))
    );
    assert_eq!(
        bundle.program_flows[0].operation,
        ProgramOperation::Custom("hy2_auth".into())
    );
}

#[test]
fn hy2_udp_relay_demo_produces_healthy_quic_datagram_path() {
    let binding = compile_file(&dsl_fixture_path("hy2_udp_relay_path.gewy"))
        .expect("hy2_udp_relay_path DSL should compile");
    let bundle = run_binding_demo(binding);
    assert_eq!(bundle.protocol_ir.len(), 1);
    assert_eq!(bundle.protocol_ir[0].entry, "udp");
    assert_eq!(bundle.program_findings.len(), 0);
    assert_eq!(bundle.module_findings.len(), 0);
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_udp_relay_datagram"))
    );
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_udp_relay_datagram"))
    );
    assert_eq!(
        bundle.program_flows[0].operation,
        ProgramOperation::Custom("hy2_udp_relay".into())
    );
}

#[test]
fn hy2_tcp_relay_demo_produces_healthy_quic_tcp_path() {
    let binding = compile_file(&dsl_fixture_path("hy2_tcp_relay_path.gewy"))
        .expect("hy2_tcp_relay_path DSL should compile");
    let bundle = run_binding_demo(binding);
    assert_eq!(bundle.protocol_ir.len(), 1);
    assert_eq!(bundle.protocol_ir[0].entry, "tcp");
    assert_eq!(bundle.program_findings.len(), 0);
    assert_eq!(bundle.module_findings.len(), 0);
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("send_tcp_request_stream"))
    );
    assert!(
        bundle.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some("receive_tcp_response_stream"))
    );
    assert_eq!(
        bundle.program_flows[0].operation,
        ProgramOperation::Custom("hy2_tcp_relay".into())
    );
}

#[test]
fn cli_rejects_pid_until_live_process_capture_is_wired() {
    let err = Cli::from_args([
        "--protocol".to_string(),
        "mysql".to_string(),
        "--entry".to_string(),
        "session".to_string(),
        "--pid".to_string(),
        "4242".to_string(),
        "--json".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--pid"));
    assert!(err.contains("live process") || err.contains("活进程"));
}

#[test]
fn cli_rejects_combined_dsl_and_protocol() {
    let err = Cli::from_args([
        "--dsl".to_string(),
        "/tmp/demo.gewy".to_string(),
        "--protocol".to_string(),
        "mysql-query".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--dsl"));
    assert!(err.contains("--protocol"));
}

#[test]
fn protocol_lookup_covers_mysql_session() {
    assert_eq!(
        protocol_dsl_path("mysql", Some("session")),
        Some(protocol_fixture_path("mysql/session").to_string())
    );
}

#[test]
fn protocol_lookup_uses_default_entry_when_none_is_provided() {
    assert_eq!(
        protocol_dsl_path("mysql", None),
        Some(protocol_fixture_path("mysql/session").to_string())
    );
    assert_eq!(
        protocol_dsl_path("amqp", None),
        Some(protocol_fixture_path("amqp/session").to_string())
    );
}

#[test]
fn cli_rejects_entry_without_protocol() {
    let err = Cli::from_args(["--entry".to_string(), "session".to_string()]).unwrap_err();
    assert!(err.contains("--entry"));
    assert!(err.contains("--protocol"));
}

#[test]
fn legacy_protocol_alias_still_resolves() {
    assert_eq!(
        protocol_dsl_path("mysql-session", None),
        Some(protocol_fixture_path("mysql/session").to_string())
    );
}

#[test]
fn cli_accepts_list_protocols_mode() {
    let cli = Cli::from_args(["--list-protocols".to_string(), "--json".to_string()]).unwrap();
    assert!(cli.list_protocols);
    assert_eq!(cli.list_entries, None);
}

#[test]
fn cli_accepts_list_entries_mode() {
    let cli = Cli::from_args(["--list-entries".to_string(), "mysql".to_string()]).unwrap();
    assert!(!cli.list_protocols);
    assert_eq!(cli.list_entries.as_deref(), Some("mysql"));
}

#[test]
fn cli_accepts_scan_all_mode() {
    let cli = Cli::from_args(["--scan-all".to_string(), "--json".to_string()]).unwrap();
    assert!(cli.scan_all);
    assert_eq!(cli.protocol_set_path, None);
}

#[test]
fn cli_accepts_html_report_format_for_scan_all() {
    let cli = Cli::from_args([
        "--scan-all".to_string(),
        "--report-format".to_string(),
        "html".to_string(),
    ])
    .unwrap();
    assert_eq!(cli.report_format, Some(ReportFormat::Html));
}

#[test]
fn cli_accepts_summary_only_html_report_without_json_flag() {
    let cli = Cli::from_args([
        "--scan-all".to_string(),
        "--summary-only".to_string(),
        "--report-format".to_string(),
        "html".to_string(),
    ])
    .unwrap();
    assert!(cli.summary_only);
    assert_eq!(cli.report_format, Some(ReportFormat::Html));
    assert!(!cli.json);
}

#[test]
fn cli_accepts_protocol_html_report_without_scan_all() {
    let cli = Cli::from_args([
        "--protocol".to_string(),
        "mysql".to_string(),
        "--entry".to_string(),
        "session".to_string(),
        "--report-format".to_string(),
        "html".to_string(),
    ])
    .unwrap();
    assert_eq!(cli.report_format, Some(ReportFormat::Html));
    assert_eq!(cli.protocol.as_deref(), Some("mysql"));
}

#[test]
fn protocol_selector_uses_scan_style_target_label_for_demo_outputs() {
    let cli = Cli::from_args([
        "--protocol".to_string(),
        "mysql".to_string(),
        "--entry".to_string(),
        "session".to_string(),
    ])
    .unwrap();
    let outputs = collect_cli_outputs(&cli, SystemTime::UNIX_EPOCH, &[], crate::UiLocale::detect())
        .expect("protocol demo outputs must render");
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].0, "scan:mysql:session");
}

#[test]
fn protocol_selector_uses_default_entry_in_target_label_when_entry_is_omitted() {
    let cli = Cli::from_args(["--protocol".to_string(), "mysql".to_string()]).unwrap();
    let outputs = collect_cli_outputs(&cli, SystemTime::UNIX_EPOCH, &[], crate::UiLocale::detect())
        .expect("default protocol demo outputs must render");
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].0, "scan:mysql:session");
}

#[test]
fn dsl_selector_falls_back_to_runtime_target_name_for_unknown_template() {
    let cli = Cli::from_args([
        "--dsl".to_string(),
        dsl_fixture_path("udp_process_debug.gewy"),
    ])
    .unwrap();
    let outputs = collect_cli_outputs(&cli, SystemTime::UNIX_EPOCH, &[], crate::UiLocale::detect())
        .expect("DSL demo outputs must render");
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].0, SOCKET_SESSION_TARGET_NAME);
}

#[test]
fn cli_rejects_protocol_set_without_scan_all() {
    let err = Cli::from_args([
        "--protocol-set".to_string(),
        "/tmp/protocols.txt".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--protocol-set"));
    assert!(err.contains("--scan-all"));
}

#[test]
fn cli_rejects_scan_all_with_protocol_selector() {
    let err = Cli::from_args([
        "--scan-all".to_string(),
        "--protocol".to_string(),
        "mysql".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--scan-all"));
    assert!(err.contains("--protocol"));
}

#[test]
fn cli_rejects_combined_list_modes() {
    let err = Cli::from_args([
        "--list-protocols".to_string(),
        "--list-entries".to_string(),
        "mysql".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--list-protocols"));
    assert!(err.contains("--list-entries"));
}

#[test]
fn list_protocols_output_includes_mysql_default_entry() {
    let text = list_protocols_text();
    assert!(text.contains("mysql (default: session)"));

    let json = list_protocols_json();
    assert!(json.contains("\"protocol\":\"mysql\""));
    assert!(json.contains("\"default_entry\":\"session\""));
    assert!(json.contains("\"entries\":["));
}

#[test]
fn list_entries_output_marks_default_entry() {
    let text = list_entries_text("ldap").expect("ldap should be present");
    assert!(text.contains("sync (default)"));
    assert!(text.contains("bind"));

    let text = list_entries_text("mysql").expect("mysql should be present");
    assert!(text.contains("query"));
    assert!(text.contains("session (default)"));
    assert!(text.contains("aliases: mysql-query, mysql_query"));

    let json = list_entries_json("mysql").expect("mysql should be present");
    assert!(json.contains("\"protocol\":\"mysql\""));
    assert!(json.contains(
        "\"mode\":\"query\",\"default\":false,\"aliases\":[\"mysql-query\",\"mysql_query\"]"
    ));
    assert!(json.contains(
        "\"mode\":\"session\",\"default\":true,\"aliases\":[\"mysql-session\",\"mysql_session\"]"
    ));
}

#[test]
fn batched_demos_and_supplied_facts_match_independent_exports() {
    let cli = Cli::from_args(["--scan-all".to_string()]).unwrap();
    let targets: Vec<_> = scan_targets_for_cli(&cli)
        .unwrap()
        .into_iter()
        .filter(|t| {
            matches!(
                (t.protocol.as_str(), t.entry.as_str()),
                ("dns", "udp") | ("http", "request") | ("mysql", "connect")
            )
        })
        .collect();
    assert_eq!(targets.len(), 3);
    let batch = collect_cli_outputs(&cli, UNIX_EPOCH, &targets, crate::UiLocale::detect()).unwrap();
    assert_eq!(batch.len(), targets.len());
    let context = gewyvern::runtime::RuntimeExportContext::discover();
    for (target, (label, export)) in targets.iter().zip(batch) {
        let independent = run_binding_demo(target.binding().unwrap());
        assert_eq!(label, target.label());
        assert_eq!(
            export,
            crate::annotate_export_trust(independent.clone(), &cli),
            "{label}"
        );
        let from_facts =
            crate::run_binding_session(target.binding().unwrap(), &independent.facts, &context)
                .unwrap();
        assert_eq!(from_facts, independent, "{label}");
    }
}

#[test]
fn all_registered_demo_exports_round_trip_and_replay_without_flow_drift() {
    let cli = Cli::from_args(["--scan-all", "--json"].map(str::to_owned)).unwrap();
    let targets = scan_targets_for_cli(&cli).unwrap();
    let outputs =
        collect_cli_outputs(&cli, UNIX_EPOCH, &targets, crate::UiLocale::detect()).unwrap();
    assert!(!targets.is_empty());
    assert_eq!(outputs.len(), targets.len());
    for (name, original) in outputs {
        let wire = original.to_json();
        let saved = gewyvern::export::ExportBundle::from_json(&wire)
            .unwrap_or_else(|err| panic!("{name} import: {err:?}"));
        assert_eq!(saved.flows, original.flows, "{name} import");
        assert!(saved.to_json() == wire, "{name} wire encoding changed");
        let replay = saved
            .replay()
            .unwrap_or_else(|err| panic!("{name} replay: {err:?}"));
        assert_eq!(replay.flows, saved.flows, "{name} replay");
        assert_eq!(replay.reasons, saved.reasons, "{name} reasons");
        assert_eq!(replay.debug_summary, saved.debug_summary, "{name} counters");
        assert!(replay.to_json() == wire, "{name} replay changed the export");
    }
}

#[test]
fn default_scan_targets_include_protocol_defaults() {
    let cli = Cli::from_args(["--scan-all".to_string()]).unwrap();
    let targets = scan_targets_for_cli(&cli).unwrap();
    assert!(
        targets
            .iter()
            .any(|target| { target.protocol == "mysql" && target.entry == "session" })
    );
    assert!(
        targets
            .iter()
            .any(|target| { target.protocol == "amqp" && target.entry == "session" })
    );
    assert!(
        targets
            .iter()
            .any(|target| { target.protocol == "mysql" && target.entry == "connect" })
    );
    assert!(
        targets
            .iter()
            .any(|target| { target.protocol == "hy2" && target.entry == "tcp" })
    );
}

#[test]
fn protocol_set_file_parses_comments_defaults_and_explicit_entries() {
    let path = std::env::temp_dir().join(format!(
        "gewyvern-protocol-set-{}.txt",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&path, "# comment\nmysql\namqp:publish\nldap bind\nmysql\n").unwrap();
    let targets = scan_targets_from_set_file(path.to_str().unwrap()).unwrap();
    fs::remove_file(&path).unwrap();

    assert_eq!(targets.len(), 3);
    assert_eq!(targets[0].protocol, "mysql");
    assert_eq!(targets[0].entry, "session");
    assert_eq!(targets[1].protocol, "amqp");
    assert_eq!(targets[1].entry, "publish");
    assert_eq!(targets[2].protocol, "ldap");
    assert_eq!(targets[2].entry, "bind");
}

#[test]
fn protocol_set_file_rejects_oversized_input() {
    let path = std::env::temp_dir().join(format!(
        "gewyvern-oversized-protocol-set-{}.txt",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&path, vec![b'x'; 256 * 1024 + 1]).unwrap();

    let error = scan_targets_from_set_file(path.to_str().unwrap()).unwrap_err();

    fs::remove_file(&path).unwrap();
    assert!(error.contains("failed to read protocol set"));
    assert!(error.contains("size limit"));
}

#[test]
fn protocol_set_directory_scans_registered_gewy_projects() {
    let root = std::env::temp_dir().join(format!(
        "gewyvern-protocol-registry-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let package_dir = root.join("mysql").join("session");
    fs::create_dir_all(&package_dir).unwrap();
    fs::write(
            package_dir.join("gewy.pkg"),
            "name=mysql_session\nversion=0.5.0\nentry=main.gewy\nregister.protocol=mysql\nregister.entry=session\nregister.default=true\n",
        )
        .unwrap();
    fs::write(
            package_dir.join("main.gewy"),
            "template(:mysql_session)\n|> window(:default_5s)\n|> reason(:udp_datagram_l1)\n|> fragment(:udp_packet_meta_fragment)\n|> fragment(:route_meta_fragment)\n",
        )
        .unwrap();

    let targets = scan_targets_from_set_file(root.to_str().unwrap()).unwrap();
    fs::remove_dir_all(&root).unwrap();

    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].protocol, "mysql");
    assert_eq!(targets[0].entry, "session");
    assert!(targets[0].dsl_path.ends_with("/mysql/session"));
}

#[test]
fn protocol_set_directory_surfaces_manifest_diagnostics() {
    let root = std::env::temp_dir().join(format!(
        "gewyvern-invalid-protocol-registry-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let package_dir = root.join("mysql").join("session");
    fs::create_dir_all(&package_dir).unwrap();
    fs::write(package_dir.join("main.gewy"), "fragment packet_meta {}").unwrap();
    fs::write(package_dir.join("gewy.pkg"), "entry=main.gewy\n").unwrap();

    let error = scan_targets_from_set_file(root.to_str().unwrap()).unwrap_err();
    fs::remove_dir_all(&root).unwrap();

    assert!(error.contains("missing register.protocol"));
    assert!(!error.contains("did not resolve any scan targets"));
}

#[test]
fn cli_rejects_remote_tcp_socket_without_explicit_flag() {
    let err = Cli::from_args(["--tcp-socket".to_string(), "0.0.0.0:9000".to_string()]).unwrap_err();
    assert!(err.contains("--ingest-mode remote-advisory"));
}

#[test]
fn cli_rejects_malformed_unix_socket_targets() {
    assert!(
        Cli::from_args([
            "--unix-socket".to_string(),
            " /tmp/gewyvern.sock".to_string()
        ])
        .is_err()
    );
    assert!(
        Cli::from_args([
            "--unix-socket".to_string(),
            "/tmp/gewyvern.sock ".to_string()
        ])
        .is_err()
    );
    assert!(
        Cli::from_args([
            "--unix-socket".to_string(),
            "bad\u{0007}socket.sock".to_string(),
        ])
        .is_err()
    );
}

#[test]
fn cli_rejects_malformed_tcp_socket_targets() {
    assert!(Cli::from_args(["--tcp-socket".to_string(), " 127.0.0.1:9000".to_string()]).is_err());
    assert!(Cli::from_args(["--tcp-socket".to_string(), "127.0.0.1:9000 ".to_string()]).is_err());
    assert!(Cli::from_args(["--tcp-socket".to_string(), "127.0.0.1:\n9000".to_string(),]).is_err());
}

#[test]
fn cli_rejects_malformed_api_socket_targets() {
    assert!(
        Cli::from_args([
            "--serve".to_string(),
            "--api-socket".to_string(),
            " 127.0.0.1:9100".to_string()
        ])
        .is_err()
    );
    assert!(
        Cli::from_args([
            "--serve".to_string(),
            "--api-socket".to_string(),
            "127.0.0.1:9100 ".to_string()
        ])
        .is_err()
    );
    assert!(
        Cli::from_args([
            "--serve".to_string(),
            "--api-socket".to_string(),
            "127.0.0.1:\n9100".to_string(),
        ])
        .is_err()
    );
}

#[test]
fn cli_rejects_retired_ingest_options_even_with_a_valid_mode() {
    for alias in ["--socket-trust", "--allow-remote-socket"] {
        let error = Cli::from_args(["--ingest-mode", "remote-advisory", alias].map(String::from))
            .unwrap_err();
        assert!(error.contains(alias));
    }
}

#[test]
fn cli_accepts_loopback_tcp_socket_without_remote_flag() {
    let cli = Cli::from_args(["--tcp-socket".to_string(), "127.0.0.1:9000".to_string()]).unwrap();
    assert_eq!(cli.ingest_mode, IngestMode::LocalAdvisory);
}

#[test]
fn cli_accepts_explicit_ingest_mode() {
    let cli = Cli::from_args([
        "--tcp-socket".to_string(),
        "0.0.0.0:9000".to_string(),
        "--ingest-mode".to_string(),
        "remote-advisory".to_string(),
    ])
    .unwrap();
    assert_eq!(cli.ingest_mode, IngestMode::RemoteAdvisory);
}

#[test]
fn cli_rejects_short_ingest_mode_names() {
    for old in ["local", "remote"] {
        let error = Cli::from_args(["--ingest-mode", old].map(String::from)).unwrap_err();
        assert!(error.contains("local-advisory") && error.contains("remote-advisory"));
    }
}

#[test]
fn cli_rejects_unknown_ingest_mode() {
    let err = Cli::from_args(["--ingest-mode".to_string(), "mystery".to_string()]).unwrap_err();
    assert!(err.contains("ingest mode") || err.contains("采集模式"));
}

#[test]
fn cli_rejects_pid_filter_for_socket_ingest() {
    let err = Cli::from_args([
        "--tcp-socket".to_string(),
        "127.0.0.1:9000".to_string(),
        "--pid".to_string(),
        "4242".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--pid"));
    assert!(err.contains("live process") || err.contains("活进程"));
}

#[test]
fn cli_rejects_api_socket_without_serve() {
    let err = Cli::from_args([
        "--tcp-socket".to_string(),
        "127.0.0.1:9000".to_string(),
        "--api-socket".to_string(),
        "127.0.0.1:9100".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--api-socket"));
    assert!(err.contains("--serve"));
}

#[test]
fn cli_rejects_remote_api_socket_without_explicit_flag() {
    let err = Cli::from_args([
        "--tcp-socket".to_string(),
        "127.0.0.1:9000".to_string(),
        "--serve".to_string(),
        "--api-socket".to_string(),
        "0.0.0.0:9100".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--allow-remote-api"));
}

#[test]
fn cli_accepts_remote_api_socket_with_explicit_flag() {
    let cli = Cli::from_args([
        "--tcp-socket".to_string(),
        "127.0.0.1:9000".to_string(),
        "--serve".to_string(),
        "--api-socket".to_string(),
        "0.0.0.0:9100".to_string(),
        "--api-admin-token".to_string(),
        "this_is_a_valid_admin_token_32_ch".to_string(),
        "--allow-remote-api".to_string(),
    ])
    .unwrap();
    assert!(cli.serve);
    assert_eq!(cli.api_socket.as_deref(), Some("0.0.0.0:9100"));
    assert!(cli.allow_remote_api);
}

#[test]
fn cli_rejects_remote_api_socket_without_admin_token() {
    let err = Cli::from_args([
        "--tcp-socket".to_string(),
        "127.0.0.1:9000".to_string(),
        "--serve".to_string(),
        "--api-socket".to_string(),
        "0.0.0.0:9100".to_string(),
        "--allow-remote-api".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("admin token") || err.contains("GEWY_API_ADMIN_TOKEN"));
}

#[test]
fn cli_rejects_invalid_api_admin_token() {
    let err = Cli::from_args([
        "--tcp-socket".to_string(),
        "127.0.0.1:9000".to_string(),
        "--api-admin-token".to_string(),
        "short".to_string(),
        "--serve".to_string(),
        "--api-socket".to_string(),
        "127.0.0.1:9100".to_string(),
    ])
    .unwrap_err();
    assert!(
        err.contains("--api-admin-token is invalid; use 32-256 non-whitespace characters")
            || err.contains("--api-admin-token is invalid")
    );
}

#[test]
fn cli_rejects_api_admin_token_with_control_characters() {
    let err = Cli::from_args([
        "--tcp-socket".to_string(),
        "127.0.0.1:9000".to_string(),
        "--api-admin-token".to_string(),
        "valid_admin_token_with_control_\u{0007}_characters__xxyyzz".to_string(),
        "--serve".to_string(),
        "--api-socket".to_string(),
        "127.0.0.1:9100".to_string(),
    ])
    .unwrap_err();
    assert!(
        err.contains("--api-admin-token is invalid; use 32-256 non-whitespace characters")
            || err.contains("--api-admin-token is invalid")
    );
}

#[test]
fn api_admin_token_resolution_accepts_environment_and_prefers_configuration() {
    assert_eq!(
        crate::cli::resolve_api_admin_token(None, Some("bad\u{0007}token".into())),
        None
    );
    assert_eq!(
        crate::cli::resolve_api_admin_token(
            None,
            Some("  runtime-api-token-abcdefghijklmnopqrstuvwxyz  ".into()),
        )
        .as_deref(),
        Some("runtime-api-token-abcdefghijklmnopqrstuvwxyz")
    );
    assert_eq!(
        crate::cli::resolve_api_admin_token(
            Some("configured-admin-token-0123456789".into()),
            Some("runtime-api-token-abcdefghijklmnopqrstuvwxyz".into()),
        )
        .as_deref(),
        Some("configured-admin-token-0123456789")
    );
    assert_eq!(
        crate::cli::resolve_api_admin_token(None, Some("   ".into())),
        None
    );
}
