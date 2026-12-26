use super::*;

#[test]
fn cli_accepts_local_debugger_console_mode() {
    let cli = Cli::from_args(["--scan-all".to_string(), "--debugger-console".to_string()])
        .expect("debugger console mode should parse");
    assert!(cli.scan_all);
    assert!(cli.debugger_console);
}

#[test]
fn cli_accepts_local_debug_session_mode() {
    let cli = Cli::from_args(["--scan-all".to_string(), "--debug-session".to_string()])
        .expect("debug session mode should parse");
    assert!(cli.scan_all);
    assert!(cli.debug_session);
}

#[test]
fn cli_rejects_debugger_console_with_other_output_modes() {
    let err = Cli::from_args([
        "--debugger-console".to_string(),
        "--http-transactions".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--debugger-console"));
    assert!(err.contains("--http-transactions"));
}

#[test]
fn cli_rejects_overlapping_local_debugger_modes() {
    let err = Cli::from_args([
        "--debugger-console".to_string(),
        "--debug-session".to_string(),
    ])
    .unwrap_err();
    assert!(err.contains("--debugger-console"));
    assert!(err.contains("--debug-session"));
}

#[test]
fn local_debugger_console_renders_machine_and_human_views() {
    let binding = compile_file(&dsl_fixture_path("http_request_path.gewy"))
        .expect("http request dsl should compile");
    let export = run_binding_demo(binding);
    let outputs = vec![("scan:http:request".to_string(), export)];

    let json_cli = Cli::from_args(["--debugger-console".to_string(), "--json".to_string()])
        .expect("json debugger console should parse");
    let json = render_debugger_console_outputs(&json_cli, &outputs);
    assert!(json.contains("\"surface\":\"local_debugger_console\""));
    assert!(json.contains("\"recommended_focus\":{\"name\":\"scan:http:request\""));
    assert!(json.contains("\"commands\":{"));
    assert!(json.contains("\"focus_debug_session\":\"cargo run -- --protocol http --entry request --debug-session --json\""));
    assert!(json.contains("\"debug_session_command\":\"cargo run -- --protocol http --entry request --debug-session --json\""));
    assert!(json.contains("\"targets\":["));

    let text_cli =
        Cli::from_args(["--debugger-console".to_string()]).expect("text debugger console parses");
    let text = render_debugger_console_outputs(&text_cli, &outputs);
    assert_eq!(
        text,
        "Targets: 1 | Priority attention: 0\nInput: demo facts (not live traffic)\nNo issue indicated by the observed evidence.\nFocus: scan:http:request [healthy]\nWhy: no debugger action is required for this target\nNext:\n  gewyvern --protocol http --entry request --debug-session"
    );
    let command = text.lines().last().unwrap().trim();
    let next = Cli::from_args(command.split_whitespace().skip(1).map(str::to_owned)).unwrap();
    assert!(next.debug_session && !next.json);
    assert_eq!(next.protocol.as_deref(), Some("http"));
    assert_eq!(next.entry.as_deref(), Some("request"));
}

#[test]
fn console_prioritizes_missing_evidence_and_keeps_all_targets() {
    let cli = Cli::from_args(["--scan-all".into(), "--debugger-console".into()]).unwrap();
    let baseline =
        run_binding_demo(compile_file(&dsl_fixture_path("http_request_path.gewy")).unwrap());
    let mut partial = baseline.clone();
    let flow = partial.program_flows[0].clone();
    push_synthetic_missing_stage_finding(
        &mut partial,
        &flow,
        "http_request_path",
        "http_request_response",
        "receive_response",
        "receive_payload",
        "send_request->receive_response",
        "emit_payload->receive_payload",
        "transport_io",
        "missing response",
        "tcp_packet_meta_fragment",
        "missing_signal:packet_observed",
    );
    let outputs = vec![
        ("tcp_demo".into(), baseline),
        ("scan:http:request".into(), partial),
    ];
    let text = render_debugger_console_outputs(&cli, &outputs);
    assert!(text.starts_with(
        "Targets: 2 | Priority attention: 1\nInput: demo facts (not live traffic)\nFocus: scan:http:request [needs evidence]"
    ));
    assert!(text.contains("Missing transition: send_request->receive_response"));
    assert!(text.ends_with("Other targets (in priority order):\n  tcp_demo [healthy]"));
    assert!(!text.contains("No issue indicated"));
    assert!(text.lines().all(|line| line.len() <= 80));
}

#[test]
fn console_empty_advisory_and_non_default_inputs_do_not_promise_a_baseline() {
    let cli = Cli::from_args([
        "--debugger-console".into(),
        "--tcp-socket".into(),
        "127.0.0.1:9000".into(),
    ])
    .unwrap();
    let empty = render_debugger_console_outputs(&cli, &[]);
    assert!(empty.contains("No health assessment"));
    assert!(!empty.contains("Focus:"));
    let mut export =
        run_binding_demo(compile_file(&dsl_fixture_path("http_request_path.gewy")).unwrap());
    export.ingest_trust_mode = "unverified_remote".into();
    let outputs = vec![("scan:http:request".into(), export.clone())];
    let text = render_debugger_console_outputs(&cli, &outputs);
    assert!(text.contains("Priority attention: 0"));
    assert!(text.contains("Input: socket facts"));
    assert!(text.contains("Focus: scan:http:request [advisory]"));
    assert!(!text.contains("healthy") && !text.contains("No issue indicated"));
    assert!(text.contains("Keep your input options"));
    assert!(!text.contains("gewyvern --protocol"));

    let plain = Cli::from_args(["--debugger-console".into()]).unwrap();
    let name = format!("scan:http:entry\x1b\n;{}", "x".repeat(150));
    let text = render_debugger_console_outputs(&plain, &[(name, export)]);
    assert!(!text.contains('\x1b') && !text.contains("\n;"));
    assert!(text.contains("... [advisory]") && text.contains("Keep your input options"));
    assert!(text.lines().all(|line| line.len() <= 80));
}

#[test]
fn local_debug_session_renders_machine_and_human_views() {
    let binding = compile_file(&dsl_fixture_path("http_request_path.gewy"))
        .expect("http request dsl should compile");
    let export = run_binding_demo(binding);
    let outputs = vec![("scan:http:request".to_string(), export)];

    let json_cli = Cli::from_args(["--debug-session".to_string(), "--json".to_string()])
        .expect("json debug session should parse");
    let json = render_debug_session_outputs(&json_cli, &outputs);
    assert!(json.contains("\"surface\":\"local_debug_session\""));
    assert!(json.contains("\"recommended_focus\":{\"name\":\"scan:http:request\""));
    assert!(json.contains("\"failure_spine\":{"));
    assert!(json.contains("\"debugger_posture\":{"));
    assert!(json.contains("\"debugger_route\":{"));
    assert!(json.contains("\"state\":\"healthy\""));
    assert!(json.contains("\"recommended_action\":\"observe_stable_baseline\""));
    assert!(json.contains("\"primary_step\":{\"kind\":\"observe\""));
    assert!(json.contains(
        "\"command\":\"cargo run -- --protocol http --entry request --json --summary-only\""
    ));
    assert!(json.contains("\"escalation_allowed\":false"));
    assert!(json.contains("\"next_steps\":["));
    assert!(json.contains("\"kind\":\"read_protocol_plan\""));
    assert!(json.contains("\"command\":\"cargo run -- --list-entries http\""));

    let text_cli =
        Cli::from_args(["--debug-session".to_string()]).expect("text debug session parses");
    let text = render_debug_session_outputs(&text_cli, &outputs);
    assert!(text.contains("debug_session: targets=1"));
    assert!(text.contains("focus: scan:http:request"));
    assert!(text.contains("posture=healthy"));
    assert!(text.contains("route=observe"));
    assert!(text.contains("escalation=false"));
}

#[test]
fn debug_focus_reuses_the_first_ranked_target_with_its_own_reading_steps() {
    let cli = Cli::from_args(["--debug-session".into(), "--json".into()]).unwrap();
    let render = |rows: &[(String, gewyvern::export::ExportBundle)]| {
        serde_json::from_str::<serde_json::Value>(&render_debug_session_outputs(&cli, rows))
            .unwrap()
    };
    let empty = render(&[]);
    assert!(empty["recommended_focus"].is_null());
    assert!(empty["targets"].as_array().unwrap().is_empty());

    let export =
        run_binding_demo(compile_file(&dsl_fixture_path("http_request_path.gewy")).unwrap());
    let outputs = vec![
        ("scan:notreal:missing".into(), export.clone()),
        ("scan:http:request".into(), export.clone()),
        ("local \"sample\"".into(), export),
    ];
    let report = render(&outputs);
    let targets = report["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 3);
    assert_eq!(report["recommended_focus"], targets[0]);
    assert_eq!(targets[0]["name"], "local \"sample\"");
    for target in targets {
        let name = target["name"].as_str().unwrap();
        let has_plan = name == "scan:http:request";
        let steps = target["next_steps"].as_array().unwrap();
        assert_eq!(target["protocol_surface"].is_object(), has_plan);
        assert_eq!(
            steps.iter().any(|s| s["kind"] == "read_protocol_plan"),
            has_plan
        );
        assert_eq!(
            steps.iter().any(|s| s["kind"] == "check_protocol_entry"),
            name == "scan:notreal:missing"
        );
    }
}

#[test]
fn local_debug_session_marks_unresolved_protocol_targets_for_entry_review() {
    let binding = compile_file(&dsl_fixture_path("http_request_path.gewy"))
        .expect("http request dsl should compile");
    let export = run_binding_demo(binding);
    let outputs = vec![("scan:notreal:missing".to_string(), export)];

    let json_cli = Cli::from_args(["--debug-session".to_string(), "--json".to_string()])
        .expect("json debug session should parse");
    let json = render_debug_session_outputs(&json_cli, &outputs);
    assert!(json.contains("\"kind\":\"check_protocol_entry\""));
    assert!(json.contains("\"command\":\"cargo run -- --list-entries notreal\""));
    assert!(!json.contains("\"kind\":\"read_protocol_plan\""));
}
