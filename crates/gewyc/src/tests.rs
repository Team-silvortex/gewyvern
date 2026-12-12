use super::*;
use gewyvern::gewyc::{
    RenderFormat, compile_binding_report_file, compile_envelope_file, compile_explain_report_file,
    compile_frontend_report_file, render_binding_report, render_envelope_report,
    render_explain_report, render_explain_report_with_focus, render_explain_report_with_options,
    render_frontend_report, render_frontend_report_with_focus, render_frontend_report_with_options,
};
use std::fs;
use std::hint::black_box;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn dsl_fixture_path(name: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("gewyc crate should live under crates/gewyc")
        .join("dsl")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn protocol_fixture_path(relative: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("gewyc crate should live under crates/gewyc")
        .join("protocols")
        .join(relative)
        .to_string_lossy()
        .into_owned()
}

fn temp_test_dir(prefix: &str) -> std::path::PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time before unix epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("gewyc-{prefix}-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&root).expect("create temp test dir");
    root
}

fn package_include_graph_benchmark_fixture() -> std::path::PathBuf {
    let root = temp_test_dir("include-graph-benchmark");
    let dependencies = root.join("dependencies");
    let modules = root.join("modules");
    fs::create_dir_all(&dependencies).unwrap();
    fs::create_dir_all(&modules).unwrap();

    let mut manifest = "name=include_graph_benchmark\nversion=0.1.0\nentry=main.gewy\n".to_string();
    for index in 0..64 {
        let dependency = dependencies.join(format!("dep_{index}"));
        fs::create_dir_all(&dependency).unwrap();
        manifest.push_str(&format!(
            "dep.dep_{index}={}\n",
            dependency.to_string_lossy()
        ));
    }
    fs::write(root.join("gewy.pkg"), manifest).unwrap();

    let mut main =
        "template :include_graph_benchmark\n|> window :default_5s\n|> reason :udp_datagram_l1\n"
            .to_string();
    for index in 0..24 {
        main.push_str(&format!("|> include \"./modules/module_{index}.gewy\"\n"));
        fs::write(
            modules.join(format!("module_{index}.gewy")),
            format!("fn helper_{index}() =\n  |> fragment :udp_packet_meta_fragment\n"),
        )
        .unwrap();
    }
    main.push_str(
        "|> fragment :udp_packet_meta_fragment\n|> fragment :route_meta_fragment\n|> fragment :sock_lineage_fragment\n|> operation :datagram_exchange\n|> program_model :include_graph_benchmark_model\n|> program_rule predicate: :process_bound, stage: :process_bound, narrative: :process_bound, dedupe: true\n",
    );
    fs::write(root.join("main.gewy"), main).unwrap();
    root
}
#[test]
fn parse_cli_defaults_to_compile_command() {
    let cli = parse_cli(
        vec!["gewyc".into(), "dsl/udp_process_debug.gewy".into()],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(
        cli,
        Cli {
            command: Command::Compile,
            emit: EmitTarget::Binding,
            path: "dsl/udp_process_debug.gewy".into(),
            output: OutputMode::Text,
            focus: None,
            compact: false,
            predicates: false,
            against: None,
            out: None,
        }
    );
}

#[test]
fn parse_cli_accepts_binding_stage_command() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "binding".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.command, Command::Compile);
    assert_eq!(cli.emit, EmitTarget::Binding);
    assert_eq!(cli.output, OutputMode::Json);
}

#[test]
fn parse_cli_accepts_diagnostics_json_mode() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "diagnostics".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.command, Command::Diagnostics);
    assert_eq!(cli.emit, EmitTarget::Diagnostics);
    assert_eq!(cli.output, OutputMode::Json);
}

#[test]
fn parse_cli_accepts_frontend_command() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "frontend".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.command, Command::Frontend);
    assert_eq!(cli.emit, EmitTarget::Frontend);
    assert_eq!(cli.output, OutputMode::Json);
}

#[test]
fn parse_cli_accepts_ir_command_and_emit_target() {
    let command = parse_cli(
        vec![
            "gewyc".into(),
            "ir".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(command.command, Command::Ir);
    assert_eq!(command.emit, EmitTarget::Ir);
    assert_eq!(command.output, OutputMode::Json);

    let emit = parse_cli(
        vec![
            "gewyc".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--emit".into(),
            "ir".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(emit.command, Command::Compile);
    assert_eq!(emit.emit, EmitTarget::Ir);
}

#[test]
fn parse_cli_accepts_explain_command() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "explain".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.command, Command::Explain);
    assert_eq!(cli.emit, EmitTarget::Explain);
    assert_eq!(cli.output, OutputMode::Json);
}

#[test]
fn parse_cli_accepts_explain_focus() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "explain".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--focus".into(),
            "validation".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.focus.as_deref(), Some("validation"));
}

#[test]
fn parse_cli_accepts_explain_binding_focus() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "explain".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--focus".into(),
            "binding".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.focus.as_deref(), Some("binding"));
}

#[test]
fn parse_cli_accepts_frontend_focus() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "frontend".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--focus".into(),
            "graph".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.focus.as_deref(), Some("graph"));
}

#[test]
fn parse_cli_accepts_compact_for_explain() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "explain".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--compact".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert!(cli.compact);
}

#[test]
fn parse_cli_rejects_focus_outside_explain() {
    let err = parse_cli(
        vec![
            "gewyc".into(),
            "diagnostics".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--focus".into(),
            "parse".into(),
        ],
        UiLocale::En,
    )
    .unwrap_err();
    assert!(err.contains("--focus is only valid with explain/frontend"));
}

#[test]
fn parse_cli_rejects_compact_outside_explain() {
    let err = parse_cli(
        vec![
            "gewyc".into(),
            "diagnostics".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--compact".into(),
        ],
        UiLocale::En,
    )
    .unwrap_err();
    assert!(err.contains("--compact is only valid with explain/frontend"));
}

#[test]
fn parse_cli_accepts_emit_and_out_flags() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--emit".into(),
            "diagnostics".into(),
            "--out".into(),
            "/tmp/gewyc-out.json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.command, Command::Compile);
    assert_eq!(cli.emit, EmitTarget::Diagnostics);
    assert_eq!(cli.out.as_deref(), Some("/tmp/gewyc-out.json"));
}

#[test]
fn parse_cli_accepts_findings_command() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "findings".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.command, Command::Findings);
    assert_eq!(cli.emit, EmitTarget::Findings);
    assert_eq!(cli.output, OutputMode::Json);
}

#[test]
fn parse_cli_accepts_stages_command() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "stages".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.command, Command::Stages);
    assert_eq!(cli.emit, EmitTarget::Stages);
    assert_eq!(cli.output, OutputMode::Json);
}

#[test]
fn parse_cli_accepts_envelope_command() {
    let cli = parse_cli(
        vec![
            "gewyc".into(),
            "envelope".into(),
            "dsl/udp_process_debug.gewy".into(),
            "--json".into(),
        ],
        UiLocale::En,
    )
    .unwrap();
    assert_eq!(cli.command, Command::Envelope);
    assert_eq!(cli.emit, EmitTarget::Envelope);
    assert_eq!(cli.output, OutputMode::Json);
}

#[test]
fn parse_cli_accepts_init_without_path() {
    let cli = parse_cli(vec!["gewyc".into(), "init".into()], UiLocale::En).unwrap();
    assert_eq!(cli.command, Command::Init);
    assert_eq!(cli.path, ".");
}

#[test]
fn parse_cli_accepts_lock_without_path() {
    let cli = parse_cli(vec!["gewyc".into(), "lock".into()], UiLocale::En).unwrap();
    assert_eq!(cli.command, Command::Lock);
    assert_eq!(cli.path, ".");
}

#[test]
fn binding_json_mentions_template_id() {
    let report = compile_binding_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let json = render_binding_report(&report, RenderFormat::Json);
    assert!(json.contains("\"surface_id\":\"gewyc.binding\""));
    assert!(json.contains(
        "\"schema_hint\":{\"family\":\"gewyc\",\"surface\":\"binding\",\"schema_version\":1}"
    ));
    assert!(json.contains("\"template_id\":\"udp_process_debug\""));
    assert!(json.contains("\"program_model\""));
}

#[test]
fn cli_envelope_collects_binding_and_stages_from_shared_entrypoint() {
    let envelope = compile_envelope_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    assert_eq!(
        envelope
            .binding
            .as_ref()
            .map(|report| report.template_id.as_str()),
        Some("udp_process_debug")
    );
    assert!(envelope.stages.parse.ok);
    assert!(envelope.stages.validation.ok);
}

#[test]
fn envelope_json_mentions_all_surfaces() {
    let envelope = compile_envelope_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let json = render_envelope_report(&envelope, RenderFormat::Json);
    assert!(json.contains("\"surface_id\":\"gewyc.envelope\""));
    assert!(json.contains(
        "\"schema_hint\":{\"family\":\"gewyc\",\"surface\":\"envelope\",\"schema_version\":1}"
    ));
    assert!(json.contains("\"binding\":"));
    assert!(json.contains("\"diagnostics\":"));
    assert!(json.contains("\"findings\":{\"summary\":"));
    assert!(json.contains("\"findings\":[]"));
    assert!(json.contains("\"stages\":"));
}

#[test]
fn init_templates_include_manifest_and_main_entry() {
    assert!(render_init_manifest("demo").contains("# gewylang package manifest"));
    assert!(render_init_manifest("demo").contains("entry=main.gewy"));
    assert!(render_init_entry("demo").contains("# main.gewy is the single package entrypoint."));
    assert!(render_init_entry("demo").contains("template :demo"));
    assert!(render_init_entry("demo").contains("|> include \"./module.gewy\""));
    assert!(render_init_entry("demo").contains("|> use :network_module"));
    assert!(render_init_module("demo").contains("# module.gewy is for reusable function units."));
    assert!(render_init_module("demo").contains("fn network_module() ="));
    assert!(render_init_module("demo").contains("  let model_name = :demo_model"));
    assert!(render_init_module("demo").contains("|> fragment :udp_packet_meta_fragment"));
    assert!(render_init_module("demo").contains("|> operation $op_name"));
    assert!(render_init_module("demo").contains("|> program_model $model_name"));
    let module = render_init_module("demo");
    assert_eq!(module.matches("|> program_rule pred: ").count(), 2);
    assert!(module.contains("|> param :sock_lineage_fragment.capture_comm, true"));
}

#[test]
fn init_normalizes_package_name_for_generated_template_ids() {
    assert_eq!(normalize_package_name("My Demo-App"), "my_demo_app");
    assert_eq!(normalize_package_name("2026 proto"), "gewy_2026_proto");
    assert_eq!(normalize_package_name("___"), "");
}

#[test]
fn initialize_package_creates_compilable_scaffold() {
    let root = temp_test_dir("init-compile").join("My Demo-App");
    initialize_package(root.to_str().unwrap()).unwrap();

    let envelope = compile_envelope_file(root.join("main.gewy").to_str().unwrap()).unwrap();
    assert_eq!(
        envelope
            .binding
            .as_ref()
            .map(|binding| binding.template_id.as_str()),
        Some("my_demo_app")
    );
    assert!(envelope.stages.parse.ok);
    assert!(envelope.stages.validation.ok);
    assert!(envelope.stages.diagnostics.ok);
}

#[test]
fn initialize_package_preserves_existing_files() {
    let root = temp_test_dir("init-preserve");
    let manifest = root.join("gewy.pkg");
    let entry = root.join("main.gewy");
    let module = root.join("module.gewy");
    fs::write(&manifest, "name=custom\nentry=main.gewy\n").unwrap();
    fs::write(&entry, "template(:custom)\n").unwrap();
    fs::write(
        &module,
        "fn custom() =\n  |> fragment(:udp_packet_meta_fragment)\n",
    )
    .unwrap();

    initialize_package(root.to_str().unwrap()).unwrap();

    assert_eq!(
        fs::read_to_string(&manifest).unwrap(),
        "name=custom\nentry=main.gewy\n"
    );
    assert_eq!(fs::read_to_string(&entry).unwrap(), "template(:custom)\n");
    assert_eq!(
        fs::read_to_string(&module).unwrap(),
        "fn custom() =\n  |> fragment(:udp_packet_meta_fragment)\n"
    );
}

#[cfg(unix)]
#[test]
fn initialize_package_does_not_follow_existing_scaffold_symlinks() {
    use std::os::unix::fs::symlink;

    let root = temp_test_dir("init-symlink");
    let outside = root.join("outside.pkg");
    let manifest = root.join("gewy.pkg");
    fs::write(&outside, "name=outside\nentry=main.gewy\n").unwrap();
    symlink(&outside, &manifest).unwrap();

    initialize_package(root.to_str().unwrap()).unwrap();

    assert_eq!(
        fs::read_to_string(&outside).unwrap(),
        "name=outside\nentry=main.gewy\n"
    );
    assert!(
        fs::symlink_metadata(&manifest)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn compiler_output_replaces_symlinks_without_touching_targets() {
    use std::os::unix::fs::{MetadataExt, symlink};

    let root = temp_test_dir("output-symlink");
    let outside = root.join("outside.json");
    let output = root.join("output.json");
    fs::write(&outside, "outside\n").unwrap();
    symlink(&outside, &output).unwrap();

    emit_output("{\"ok\":true}", output.to_str(), UiLocale::En);

    assert_eq!(fs::read_to_string(&outside).unwrap(), "outside\n");
    assert_eq!(fs::read_to_string(&output).unwrap(), "{\"ok\":true}");
    let metadata = fs::symlink_metadata(&output).unwrap();
    assert!(!metadata.file_type().is_symlink());
    assert_eq!(metadata.mode() & 0o777, 0o600);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn frontend_command_renders_pipeline_graph_summary() {
    let report = compile_frontend_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let text = render_frontend_report(&report, RenderFormat::Text);
    let json = render_frontend_report(&report, RenderFormat::Json);
    assert!(text.contains("kind=pipeline"));
    assert!(text.contains("function_nodes:"));
    assert!(text.contains("graph_nodes:"));
    assert!(text.contains("graph_edges:"));
    assert!(json.contains("\"surface_id\":\"gewyc.frontend\""));
    assert!(json.contains(
        "\"schema_hint\":{\"family\":\"gewyc\",\"surface\":\"frontend\",\"schema_version\":1}"
    ));
    assert!(json.contains("\"kind\":\"pipeline\""));
    assert!(json.contains("\"graph_edges\""));
}

#[test]
fn frontend_command_focuses_graph_section() {
    let report = compile_frontend_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let text =
        render_frontend_report_with_focus(&report, RenderFormat::Text, Some(FrontendFocus::Graph));
    let json =
        render_frontend_report_with_focus(&report, RenderFormat::Json, Some(FrontendFocus::Graph));
    assert!(text.contains("focus=graph"));
    assert!(text.contains("graph_nodes:"));
    assert!(text.contains("graph_edges:"));
    assert!(json.contains("\"focus\":\"graph\""));
    assert!(json.contains("\"focused_report\""));
}

#[test]
fn frontend_command_focuses_expansion_section() {
    let report = compile_frontend_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let text = render_frontend_report_with_focus(
        &report,
        RenderFormat::Text,
        Some(FrontendFocus::Expansion),
    );
    let json = render_frontend_report_with_focus(
        &report,
        RenderFormat::Json,
        Some(FrontendFocus::Expansion),
    );
    assert!(text.contains("focus=expansion"));
    assert!(text.contains("expansion_previews:"));
    assert!(json.contains("\"focus\":\"expansion\""));
    assert!(json.contains("\"expansion_previews\""));
}

#[test]
fn frontend_command_compact_text_stays_short() {
    let report = compile_frontend_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let text = render_frontend_report_with_options(&report, RenderFormat::Text, None, true);
    assert!(text.contains("kind=pipeline"));
    assert!(text.contains("includes="));
    assert!(!text.contains("function_nodes:"));
    assert!(!text.contains("graph_nodes:"));
}

#[test]
fn explain_command_renders_human_oriented_compiler_summary() {
    let report = compile_explain_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let text = render_explain_report(&report, RenderFormat::Text);
    let json = render_explain_report(&report, RenderFormat::Json);
    assert!(text.contains("surface=explain"));
    assert!(text.contains("frontend:"));
    assert!(text.contains("validation:"));
    assert!(json.contains("\"surface_id\":\"gewyc.explain\""));
    assert!(json.contains(
        "\"schema_hint\":{\"family\":\"gewyc\",\"surface\":\"explain\",\"schema_version\":1}"
    ));
    assert!(json.contains("\"summary\""));
    assert!(json.contains("\"findings\""));
}

#[test]
fn explain_command_focuses_validation_section() {
    let report = compile_explain_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let text = render_explain_report_with_focus(
        &report,
        RenderFormat::Text,
        Some(ExplainFocus::Validation),
    );
    let json = render_explain_report_with_focus(
        &report,
        RenderFormat::Json,
        Some(ExplainFocus::Validation),
    );
    assert!(text.contains("focus=validation"));
    assert!(text.contains("unsupported_payload_offsets="));
    assert!(json.contains("\"focus\":\"validation\""));
    assert!(json.contains("\"focused_report\""));
}

#[test]
fn explain_command_focuses_binding_section() {
    let report = compile_explain_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let text =
        render_explain_report_with_focus(&report, RenderFormat::Text, Some(ExplainFocus::Binding));
    let json =
        render_explain_report_with_focus(&report, RenderFormat::Json, Some(ExplainFocus::Binding));
    assert!(text.contains("focus=binding"));
    assert!(text.contains("lowered_binding_summary="));
    assert!(text.contains("binding_delta"));
    assert!(text.contains("binding_note="));
    assert!(json.contains("\"focus\":\"binding\""));
    assert!(json.contains("\"lowered_binding_summary\""));
    assert!(json.contains("\"frontend_lowering_delta\""));
    assert!(json.contains("\"binding_shape_note\""));
}

#[test]
fn explain_command_compact_text_stays_short() {
    let report = compile_explain_report_file(&dsl_fixture_path("udp_process_debug.gewy")).unwrap();
    let text = render_explain_report_with_options(&report, RenderFormat::Text, None, true);
    assert!(text.contains("surface=explain ok=true"));
    assert!(text.contains("template=udp_process_debug"));
    assert!(!text.contains("frontend:"));
    assert!(!text.contains("validation:"));
}

#[test]
fn lock_writes_resolved_dependency_and_source_entries() {
    let root = std::env::temp_dir().join(format!("gewy-lock-{}", std::process::id()));
    let app_dir = root.join("app");
    let registry_dir = root.join("registry");
    let dep_dir = registry_dir.join("udp_stdlib");
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::create_dir_all(&dep_dir).unwrap();
    std::fs::write(
        app_dir.join("gewy.pkg"),
        format!(
            "name=lock_demo\nversion=0.1.0\nentry=main.gewy\nsource.local={}\ndep.std=source:local/udp_stdlib\n",
            registry_dir.to_string_lossy()
        ),
    )
    .unwrap();
    std::fs::write(app_dir.join("main.gewy"), "template(:lock_demo)\n").unwrap();

    let lock = gewyvern::dsl::build_lockfile(app_dir.to_str().unwrap()).unwrap();
    assert!(lock.contains("name=lock_demo"));
    assert!(lock.contains("source.local="));
    assert!(lock.contains("dep.std="));
}

#[test]
#[ignore = "benchmark"]
fn benchmark_gewyc_binding_report_udp_process_debug() {
    let path = dsl_fixture_path("udp_process_debug.gewy");
    let start = Instant::now();
    let mut total_rules = 0usize;
    for _ in 0..200 {
        let report = compile_binding_report_file(&path).unwrap();
        total_rules += report
            .program_model
            .as_ref()
            .map(|model| model.rules)
            .unwrap_or(0);
    }
    let elapsed = start.elapsed();
    assert!(total_rules > 0);
    eprintln!(
        "benchmark_gewyc_binding_report_udp_process_debug: iterations=200 total_rules={} elapsed_ms={:.3}",
        total_rules,
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_gewyc_frontend_report_udp_process_debug() {
    let path = dsl_fixture_path("udp_process_debug.gewy");
    let start = Instant::now();
    let mut total_functions = 0usize;
    for _ in 0..200 {
        let report = compile_frontend_report_file(&path).unwrap();
        total_functions += report.function_count;
    }
    let elapsed = start.elapsed();
    assert!(total_functions > 0);
    eprintln!(
        "benchmark_gewyc_frontend_report_udp_process_debug: iterations=200 total_functions={} elapsed_ms={:.3}",
        total_functions,
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_gewyc_explain_report_udp_process_debug() {
    let path = dsl_fixture_path("udp_process_debug.gewy");
    let start = Instant::now();
    let mut total_findings = 0usize;
    for _ in 0..100 {
        let report = compile_explain_report_file(&path).unwrap();
        total_findings += report.findings.findings.len();
    }
    let elapsed = start.elapsed();
    eprintln!(
        "benchmark_gewyc_explain_report_udp_process_debug: iterations=100 total_findings={} elapsed_ms={:.3}",
        total_findings,
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_gewyc_envelope_report_udp_process_debug() {
    let path = dsl_fixture_path("udp_process_debug.gewy");
    let start = Instant::now();
    let mut total_stage_count = 0usize;
    for _ in 0..100 {
        let report = compile_envelope_file(&path).unwrap();
        total_stage_count += report.stages.parse.ok as usize;
        total_stage_count += report.stages.validation.ok as usize;
        total_stage_count += report.stages.diagnostics.ok as usize;
    }
    let elapsed = start.elapsed();
    assert!(total_stage_count > 0);
    eprintln!(
        "benchmark_gewyc_envelope_report_udp_process_debug: iterations=100 stage_flags={} elapsed_ms={:.3}",
        total_stage_count,
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_gewyc_lockfile_protocol_publish_package() {
    let root = protocol_fixture_path("amqp/publish");
    let start = Instant::now();
    let mut total_len = 0usize;
    for _ in 0..100 {
        let lock = gewyvern::dsl::build_lockfile(&root).unwrap();
        total_len += lock.len();
    }
    let elapsed = start.elapsed();
    assert!(total_len > 0);
    eprintln!(
        "benchmark_gewyc_lockfile_protocol_publish_package: iterations=100 total_len={} elapsed_ms={:.3}",
        total_len,
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_protocol_registry_strict_scan() {
    let root = protocol_fixture_path("");
    let start = Instant::now();
    let mut total_profiles = 0usize;
    for _ in 0..20 {
        let profiles = gewyvern::protocol_profiles::validate_protocol_registry_dir(&root).unwrap();
        total_profiles += profiles.len();
        black_box(profiles);
    }
    let elapsed = start.elapsed();
    assert!(total_profiles > 0);
    eprintln!(
        "benchmark_protocol_registry_strict_scan: iterations=20 total_profiles={} elapsed_ms={:.3}",
        total_profiles,
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_protocol_catalog_snapshot_batch_resolution() {
    let targets = gewyvern::protocol_profiles::default_protocol_scan_set()
        .into_iter()
        .take(24)
        .map(|profile| (profile.protocol, profile.entry))
        .collect::<Vec<_>>();

    let baseline_start = Instant::now();
    let mut baseline_resolved = 0usize;
    for _ in 0..5 {
        for (protocol, entry) in &targets {
            let profile = gewyvern::protocol_profiles::resolve_protocol_profile(
                black_box(protocol),
                Some(black_box(entry)),
            )
            .unwrap();
            baseline_resolved += 1;
            black_box(profile);
        }
    }
    let baseline_elapsed = baseline_start.elapsed();

    let snapshot_start = Instant::now();
    let mut snapshot_resolved = 0usize;
    for _ in 0..5 {
        let catalog = gewyvern::protocol_profiles::ProtocolCatalogSnapshot::discover();
        for (protocol, entry) in &targets {
            let profile = catalog
                .resolve_protocol_profile(black_box(protocol), Some(black_box(entry)))
                .unwrap();
            snapshot_resolved += 1;
            black_box(profile);
        }
    }
    let snapshot_elapsed = snapshot_start.elapsed();

    assert_eq!(baseline_resolved, snapshot_resolved);
    eprintln!(
        "benchmark_protocol_catalog_snapshot_batch_resolution: iterations=5 targets={} baseline_ms={:.3} snapshot_ms={:.3}",
        targets.len(),
        baseline_elapsed.as_secs_f64() * 1000.0,
        snapshot_elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_gewylang_parse_lower_smtp_data_path() {
    let source = fs::read_to_string(dsl_fixture_path("smtp_data_path.gewy")).unwrap();
    let start = Instant::now();
    let mut total_rules = 0usize;
    for _ in 0..200 {
        let binding = gewyvern::dsl::parse_str_unvalidated(black_box(&source)).unwrap();
        total_rules += binding
            .template
            .program_model
            .as_ref()
            .map(|model| model.rules.len())
            .unwrap_or(0);
        black_box(binding);
    }
    let elapsed = start.elapsed();
    assert!(total_rules > 0);
    eprintln!(
        "benchmark_gewylang_parse_lower_smtp_data_path: iterations=200 source_bytes={} total_rules={} elapsed_ms={:.3}",
        source.len(),
        total_rules,
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_gewylang_parse_lower_frontend_smtp_data_path() {
    let source = fs::read_to_string(dsl_fixture_path("smtp_data_path.gewy")).unwrap();
    let start = Instant::now();
    let mut total_steps = 0usize;
    for _ in 0..200 {
        let (binding, frontend) =
            gewyvern::dsl::parse_str_with_frontend_unvalidated(black_box(&source)).unwrap();
        total_steps += frontend.merged_step_count;
        black_box((binding, frontend));
    }
    let elapsed = start.elapsed();
    assert!(total_steps > 0);
    eprintln!(
        "benchmark_gewylang_parse_lower_frontend_smtp_data_path: iterations=200 source_bytes={} total_steps={} elapsed_ms={:.3}",
        source.len(),
        total_steps,
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
#[ignore = "benchmark"]
fn benchmark_gewylang_package_include_graph() {
    let root = package_include_graph_benchmark_fixture();
    let start = Instant::now();
    let mut total_functions = 0usize;
    for _ in 0..500 {
        let report = compile_frontend_report_file(black_box(root.to_str().unwrap())).unwrap();
        total_functions += report.function_count;
        black_box(report);
    }
    let elapsed = start.elapsed();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(total_functions, 12_000);
    eprintln!(
        "benchmark_gewylang_package_include_graph: iterations=500 modules=24 dependencies=64 total_functions={} elapsed_ms={:.3}",
        total_functions,
        elapsed.as_secs_f64() * 1000.0
    );
}
