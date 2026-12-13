use std::process::Command;

fn gewyc(argument: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .arg(argument)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
        .expect("gewyc should start")
}

#[test]
fn catalog_is_source_free_selective_and_rejects_invalid_queries_before_writing() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gewyc"))
            .arg("catalog")
            .args(args)
            .output()
            .unwrap()
    };
    let index = run(&["--json"]);
    assert!(index.status.success());
    let json = String::from_utf8(index.stdout).unwrap();
    assert!(json.contains("\"surface_id\":\"gewyc.catalog\""));
    assert!(json.contains("\"index\":"));
    assert!(!json.contains("\"sections\":"));
    let focused = run(&["transactions", "coap_get", "--json"]);
    assert!(focused.status.success());
    let json = String::from_utf8(focused.stdout).unwrap();
    assert!(json.contains("\"coap_token\":\"opaque\""));
    assert!(!json.contains("sip_invite"));
    let dir = std::env::temp_dir().join(format!("gewyc-catalog-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let target = dir.join("result.json");
    let path = target.to_str().unwrap();
    assert!(
        run(&["--json", "transactions", "coap_get", "--out", path])
            .status
            .success()
    );
    let saved = std::fs::read_to_string(&target).unwrap();
    assert_eq!(saved.trim(), json.trim());
    for args in [
        &["unknown"][..],
        &["transactions", "syslog_udp"],
        &["all", "key"],
        &["--emit", "ir"],
        &["parameters", "unknown", "--out", path],
        &["types", "atom", "extra"],
        &["--out", "--json"],
    ] {
        let bad = run(args);
        assert_eq!(bad.status.code(), Some(2), "{args:?}");
        assert!(bad.stdout.is_empty() && !bad.stderr.is_empty());
    }
    assert_eq!(std::fs::read_to_string(&target).unwrap(), saved);
    std::fs::remove_dir_all(dir).unwrap();
}

fn from_stdin(command: &str, input: &str, extra: &[&str]) -> std::process::Output {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .args([command, "-"])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn preflight_reads_the_same_draft_from_file_and_stdin_without_replacing_on_input_error() {
    let run = |input: &str, extra: &[&str]| {
        from_stdin("preflight", input, &[&["--json"][..], extra].concat())
    };
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/examples/coap-get.preflight.json");
    let source = std::fs::read_to_string(&path).unwrap();
    let file = Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .arg("preflight")
        .arg(&path)
        .arg("--json")
        .output()
        .unwrap();
    assert!(file.status.success() && file.stderr.is_empty());
    let stdin = run(&source, &[]);
    assert!(stdin.status.success());
    assert_eq!(file.stdout, stdin.stdout);
    let valid = String::from_utf8(file.stdout).unwrap();
    assert!(valid.contains("\"surface_id\":\"gewyc.preflight\""));
    assert!(valid.contains("\"valid\":true"));
    assert!(!valid.contains("\"repair\""));
    let dir = std::env::temp_dir().join(format!("gewyc-draft-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let target = dir.join("result.json");
    let out = ["--out", target.to_str().unwrap()];
    let invalid = run(&source.replace("coap_token", "other_field"), &out);
    assert!(invalid.status.success() && invalid.stdout.is_empty());
    let saved = std::fs::read_to_string(&target).unwrap();
    assert!(saved.contains("\"valid\":false") && saved.contains("\"code\":\"transaction_key\""));
    assert!(!saved.contains("\"repair\""));
    for input in ["{", &" ".repeat(65537)] {
        let bad = run(input, &out);
        assert_eq!(bad.status.code(), Some(2));
        assert!(bad.stdout.is_empty() && !bad.stderr.is_empty());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), saved);
    }
    for args in [
        &["preflight"][..],
        &["preflight", "one", "two"],
        &["preflight", "--emit", "ir"],
        &["preflight", "-", "--patch"],
        &["preflight", "-", "--json", "--patch", "--patch"],
        &["catalog", "--json", "--patch"],
    ] {
        let bad = Command::new(env!("CARGO_BIN_EXE_gewyc"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(bad.status.code(), Some(2));
        assert!(bad.stdout.is_empty() && !bad.stderr.is_empty());
    }
    let partial = source.replace("0..128", "0..64");
    let patch = run(&partial, &["--patch"]);
    assert!(patch.status.success() && patch.stderr.is_empty());
    let json = String::from_utf8(patch.stdout).unwrap();
    assert!(json.contains("\"op\":\"test\"") && json.contains("\"status\":\"complete\""));
    assert!(json.contains("\"valid\":false"));
    let draft = dir.join("draft.json");
    std::fs::write(&draft, &partial).unwrap();
    let from_file = Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .args(["preflight", "--patch", "--json"])
        .arg(&draft)
        .args(out)
        .output()
        .unwrap();
    assert!(from_file.status.success() && from_file.stdout.is_empty());
    assert_eq!(
        std::fs::read_to_string(&target).unwrap().trim(),
        json.trim()
    );
    let overwrite = Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .arg("preflight")
        .arg(&draft)
        .args(["--patch", "--json", "--out"])
        .arg(dir.join("./draft.json"))
        .output()
        .unwrap();
    assert_eq!(overwrite.status.code(), Some(2));
    assert_eq!(std::fs::read_to_string(&draft).unwrap(), partial);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn generate_roundtrips_through_the_file_compiler_and_preserves_previous_output_on_error() {
    let input = include_str!("../../../docs/examples/coap-get.preflight.json");
    let dir = std::env::temp_dir().join(format!("gewyc-generate-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let draft = dir.join("draft.json");
    let source = dir.join("demo.gewy");
    std::fs::write(&draft, input).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gewyc"))
            .args(args)
            .output()
            .unwrap()
    };
    let path = source.to_str().unwrap();
    let draft_path = draft.to_str().unwrap();
    let saved = run(&["generate", draft_path, "--template", "demo", "--out", path]);
    assert!(saved.status.success() && saved.stdout.is_empty() && saved.stderr.is_empty());
    let bytes = std::fs::read(&source).unwrap();
    assert!(bytes.starts_with(b"fn demo_rules() =\n") && bytes.ends_with(b"\n"));
    let stdin = from_stdin("generate", input, &["--template", "demo"]);
    assert!(stdin.status.success());
    assert_eq!(stdin.stdout, bytes);
    let json = from_stdin("generate", input, &["--json", "--template", "demo"]);
    assert!(json.status.success());
    let report = String::from_utf8(json.stdout).unwrap();
    assert!(report.contains("\"surface_id\":\"gewyc.generate\""));
    assert!(report.contains("\"binding_equal\":true"));
    for (command, marker) in [
        ("findings", "\"findings\":[]"),
        ("envelope", "\"has_binding\":true"),
    ] {
        let file = run(&[command, path, "--json"]);
        assert!(file.status.success());
        let report = String::from_utf8(file.stdout).unwrap();
        assert!(
            report.contains(marker) && report.contains("\"finding_count\":0"),
            "{report}"
        );
    }
    for invalid in [
        "{",
        &input.replace("0..128", "0..64"),
        r#"{"fragments":["sock_lineage_fragment"],"observations":[{"pred":"process_bound","narr":"$name"}]}"#,
    ] {
        let bad = from_stdin("generate", invalid, &["--out", path, "--json"]);
        assert_eq!(bad.status.code(), Some(2));
        assert!(bad.stdout.is_empty() && !bad.stderr.is_empty());
    }
    for args in [
        &["generate", draft_path, "--out", draft_path][..],
        &["generate", draft_path, "--template", "Bad", "--out", path],
        &["generate", draft_path, "--template", "a", "--template", "b"],
        &["generate", draft_path, "--template"],
        &["generate", draft_path, "--json", "--patch"],
        &["preflight", draft_path, "--template", "demo"],
    ] {
        let bad = run(args);
        assert_eq!(bad.status.code(), Some(2), "{args:?}");
        assert!(bad.stdout.is_empty() && !bad.stderr.is_empty());
    }
    assert_eq!(std::fs::read(&source).unwrap(), bytes);
    assert_eq!(std::fs::read_to_string(&draft).unwrap(), input);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn help_flags_write_usage_to_stdout_and_succeed() {
    for argument in ["-h", "--help"] {
        let output = gewyc(argument);
        assert!(output.status.success(), "{argument} should succeed");
        assert!(
            output.stderr.is_empty(),
            "{argument} should not write stderr"
        );
        let stdout = String::from_utf8(output.stdout).expect("help should be UTF-8");
        assert!(stdout.starts_with("usage: gewyc "));
        assert!(stdout.contains("gewyc init [dir]"));
        assert!(stdout.contains("gewyc generate <draft.json|-> [--template ID]"));
    }
}

#[test]
fn version_flags_write_workspace_version_to_stdout_and_succeed() {
    for argument in ["-V", "--version"] {
        let output = gewyc(argument);
        assert!(output.status.success(), "{argument} should succeed");
        assert!(
            output.stderr.is_empty(),
            "{argument} should not write stderr"
        );
        assert_eq!(
            String::from_utf8(output.stdout)
                .expect("version should be UTF-8")
                .trim(),
            concat!("gewyc ", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn readme_shows_a_real_cassandra_compiler_excerpt() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .current_dir(&root)
        .arg("protocols/cassandra/error/main.gewy")
        .output()
        .unwrap();
    assert!(output.status.success());
    let compiler = String::from_utf8(output.stdout).unwrap();
    let readme = std::fs::read_to_string(root.join("README.md"))
        .unwrap()
        .replace("\r\n", "\n");
    let excerpt = readme
        .split("```text\n")
        .find(|block| block.starts_with("window="))
        .unwrap()
        .split_once("\n```")
        .unwrap()
        .0;
    assert!(excerpt.contains("program_model="));
    assert!(
        compiler.contains(excerpt),
        "README differs from gewyc: {compiler}"
    );
}

#[test]
fn language_page_shows_the_actual_cassandra_predicate_diff() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .current_dir(&root)
        .args([
            "ir",
            "protocols/cassandra/error/main.gewy",
            "--predicates",
            "--against",
            "protocols/cassandra/result/main.gewy",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    let text = String::from_utf8(result.stdout).unwrap();
    let changes = text.lines().skip(2).collect::<Vec<_>>().join("\n");
    let page = std::fs::read_to_string(root.join("GEWYLANG.md")).unwrap();
    assert!(!changes.is_empty());
    assert!(
        page.replace("\r\n", "\n")
            .contains(&format!("```text\n{changes}\n```"))
    );
}

#[test]
fn first_program_reports_type_errors_without_writing_a_binding() {
    use std::{env, fs};
    let page = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../GEWYLANG.md"))
        .unwrap()
        .replace("\r\n", "\n");
    let program = page
        .split_once("```gewy compile\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let dir = env::temp_dir().join(format!("gewyc-first-program-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |source: &str, args: &[&str]| {
        fs::write(dir.join("example.gewy"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_gewyc"))
            .current_dir(&dir)
            .arg("example.gewy")
            .args(args)
            .env("LC_ALL", "C")
            .env("LC_MESSAGES", "C")
            .env("LANG", "C")
            .output()
            .unwrap()
    };
    let call = "|> use :udp_rules, true";
    for (arg, expected) in [(", true", "true"), ("", "false")] {
        let result = run(
            &program.replace(call, &format!("|> use :udp_rules{arg}")),
            &[],
        );
        assert!(result.status.success());
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(text.contains(&format!(
            "param=sock_lineage_fragment.capture_comm={expected}"
        )));
    }
    let bad = program.replace(call, "|> use :udp_rules, 5000");
    let result = run(&bad, &["--out", "binding.txt"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert!(!dir.join("binding.txt").exists());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(error.contains("GEWYC-PARSE-ARGUMENT-TYPE-MISMATCH"));
    let line = program.lines().position(|line| line == call).unwrap() + 1;
    assert!(error.contains(&format!("{line}:4:")));
    assert!(error.contains("parameter 'comm' expects bool-compatible value, got '5000'"));
    let json = run(&bad, &["--json"]);
    assert_eq!(json.status.code(), Some(1));
    assert!(json.stdout.is_empty());
    assert_eq!(
        String::from_utf8(json.stderr).unwrap().trim(),
        "dsl compile failed"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ir_command_emits_a_versioned_analysis_ir_surface() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("gewyc crate should live under crates/gewyc")
        .join("dsl/udp_process_debug.gewy");
    let output = Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .arg("ir")
        .arg(path)
        .arg("--json")
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
        .expect("gewyc ir should start");

    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("IR output should be UTF-8");
    assert!(stdout.contains("\"surface_id\":\"gewyc.ir\""));
    assert!(stdout.contains(
        "\"language_contract\":{\"language\":\"gewylang\",\"syntax_version\":1,\"stage\":\"analysis_ir\",\"stage_version\":1}"
    ));
}

#[test]
fn predicate_inspection_is_opt_in_and_has_its_own_golden_digest() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dsl/mqtt_publish_path.gewy"
    );
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gewyc"))
            .args(args)
            .output()
            .unwrap()
    };
    let golden =
        "sha256:predicate-v1:8f2274688e084d612dcd1f7ebec456025d07197d64741efe39d9749dec620e11";
    let text = run(&["ir", path, "--predicates"]);
    assert!(text.status.success());
    assert_eq!(String::from_utf8(text.stdout).unwrap().trim(), golden);
    let json = run(&[path, "--emit", "ir", "--predicates", "--json"]);
    assert!(json.status.success());
    let out = String::from_utf8(json.stdout).unwrap();
    assert!(
        out.contains("\"surface_id\":\"gewyc.ir.predicates\"") && out.contains("\"payload\":{")
    );
    assert!(out.contains(golden) && out.contains("\"first_byte_value\":64"));
    let old = run(&["ir", path, "--json"]);
    assert!(old.status.success());
    assert!(
        !String::from_utf8(old.stdout)
            .unwrap()
            .contains("predicate_fingerprint")
    );
    assert_eq!(
        run(&["binding", path, "--predicates"]).status.code(),
        Some(2)
    );
}

#[test]
fn predicate_comparison_locates_both_operands_in_a_real_template() {
    use std::{env, fs};
    let baseline = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dsl/mqtt_publish_path.gewy"
    );
    let dir = env::temp_dir().join(format!("gewyc-compare-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let candidate = dir.join("candidate.gewy");
    let source = fs::read_to_string(baseline).unwrap();
    let changed = source.replace("byte0_mask:0xff:0x40", "byte0_mask:0xff:0x50");
    assert_ne!(source, changed);
    fs::write(&candidate, changed).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gewyc"))
            .args(args)
            .output()
            .unwrap()
    };
    let path = candidate.to_str().unwrap();
    let diff = run(&["ir", path, "--predicates", "--against", baseline, "--json"]);
    let same = run(&[path, "--emit", "ir", "--predicates", "--against", path]);
    let bad = run(&[
        "ir",
        path,
        "--predicates",
        "--against",
        dir.join("missing.gewy").to_str().unwrap(),
    ]);
    fs::remove_dir_all(dir).unwrap();
    assert!(
        diff.status.success(),
        "{}",
        String::from_utf8_lossy(&diff.stderr)
    );
    let json = String::from_utf8(diff.stdout).unwrap();
    assert!(json.contains("\"surface_id\":\"gewyc.ir.predicates.diff\""));
    assert!(json.contains("\"before_fingerprint\":\"sha256:predicate-v1:8f2274688e084d612dcd1f7ebec456025d07197d64741efe39d9749dec620e11\""));
    assert!(json.contains("\"changes\":[{\"pointer\":\"/program/5/args/first_byte_value\",\"kind\":\"modified\"},{\"pointer\":\"/reason/value/5/args/first_byte_value\",\"kind\":\"modified\"}]"));
    assert!(same.status.success());
    assert!(
        String::from_utf8(same.stdout)
            .unwrap()
            .contains("identical predicates")
    );
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty());
    for args in [
        vec!["ir", baseline, "--against", baseline],
        vec!["ir", baseline, "--predicates", "--against", "--json"],
        vec![
            "ir",
            baseline,
            "--predicates",
            "--against",
            baseline,
            "--against",
            baseline,
        ],
    ] {
        assert_eq!(run(&args).status.code(), Some(2));
    }
}

#[test]
fn binding_command_emits_a_versioned_binding_ir_surface() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("gewyc crate should live under crates/gewyc")
        .join("dsl/udp_process_debug.gewy");
    let output = Command::new(env!("CARGO_BIN_EXE_gewyc"))
        .arg("binding")
        .arg(path)
        .arg("--json")
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
        .expect("gewyc binding should start");

    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).expect("binding output should be UTF-8");
    assert!(stdout.contains("\"surface_id\":\"gewyc.binding\""));
    assert!(stdout.contains(
        "\"language_contract\":{\"language\":\"gewylang\",\"syntax_version\":1,\"stage\":\"binding_ir\",\"stage_version\":1}"
    ));
}
