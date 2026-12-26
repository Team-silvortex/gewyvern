use super::*;
use gewyvern::evidence::http::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

const TIMING: &str = include_str!("../../docs/fixtures/http-evidence-timing-synthetic.json");

#[test]
fn offline_modes_match_library_results_and_do_not_bootstrap_or_disclose_private_fields() {
    let sandbox = Sandbox::new("http-offline");
    let config = sandbox.path("invalid-config");
    let path = sandbox.path("private-source.json");
    fs::write(&config, "not a config").unwrap();
    let run = |json_mode: bool| {
        let mut cmd = sandbox.gewyvern_command();
        cmd.env("GEWY_CONFIG_FILE", &config)
            .args(["evidence", "http"]);
        if json_mode {
            cmd.arg("--json");
        }
        cmd.arg("--report").arg(&path).output().unwrap()
    };
    let mut empty: Value = serde_json::from_str(TIMING).unwrap();
    empty["connections"] = json!([]);
    let empty = empty.to_string();
    for (input, exit, snippets) in [
        (
            include_str!("../../docs/fixtures/http-evidence-prefix-synthetic.json"),
            0,
            &[
                "Verified status prefixes: 2",
                "not complete responses",
                "does not pair requests",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/http-evidence-sequence-synthetic.json"),
            3,
            &["2 interim, 4 final", "connections[2]", "current chunk only"][..],
        ),
        (
            TIMING,
            0,
            &[
                "GET 503",
                "connections[0].transactions[1]",
                "not a root cause",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/http-evidence-rolling-synthetic.json"),
            3,
            &[
                "17 retired",
                "1 completed, 1 pending",
                "unfinished uploads: 1",
                "open_at_stop",
                "do not prove a timeout",
            ][..],
        ),
        (
            &empty,
            3,
            &["no HTTP/1.1 statuses", "No completed request timings"][..],
        ),
    ] {
        fs::write(&path, input).unwrap();
        let text = run(false);
        let machine = run(true);
        for result in [&text, &machine] {
            assert_eq!(result.status.code(), Some(exit), "{result:?}");
            assert!(result.stderr.is_empty());
            let stdout = String::from_utf8_lossy(&result.stdout);
            for secret in [
                "synthetic-private",
                "private-source",
                "socket_cookie",
                "853920001",
                "local_port",
            ] {
                assert!(!stdout.contains(secret), "leaked {secret}");
            }
        }
        assert_eq!(
            serde_json::from_slice::<Value>(&machine.stdout).unwrap(),
            serde_json::to_value(diagnose(input).unwrap()).unwrap()
        );
        let display = String::from_utf8(text.stdout).unwrap();
        for snippet in snippets {
            assert!(display.contains(snippet), "{snippet}: {display}");
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), input);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn usage_is_discoverable_and_ambiguous_options_are_not_accepted() {
    let sandbox = Sandbox::new("http-options");
    for args in [
        &["evidence", "--json"][..],
        &["evidence", "other", "--json"],
    ] {
        let result = sandbox.gewyvern_command().args(args).output().unwrap();
        assert_machine_error(&result, "evidence_options_invalid", "input", false, 2);
    }
    for args in [
        &["--help"][..],
        &["evidence", "--help"],
        &["evidence", "http", "-h"],
    ] {
        let out = sandbox.gewyvern_command().args(args).output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        assert!(
            String::from_utf8(out.stdout)
                .unwrap()
                .contains("gewyvern evidence http --report")
        );
    }
    for args in [
        &[][..],
        &["--report"],
        &["--report", ""],
        &["--tcp", "file"],
        &["--report", "file", "--json"],
        &["--report", "file", "--report", "file"],
        &["--report", "--status"],
        &["--help"],
        &["--report", "file", "extra"],
    ] {
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", "http", "--json"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, "evidence_http_options_invalid", "input", false, 2);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn broken_reports_and_read_errors_are_machine_readable_without_echoing_input() {
    let sandbox = Sandbox::new("http-read");
    let path = sandbox.path("private-filename");
    let check = |code, category| {
        let result = sandbox
            .gewyvern_command()
            .args(["evidence", "http", "--report"])
            .arg(&path)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert_machine_error(&result, code, category, false, 2);
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(!error.contains("private-"));
        error
    };
    let unreadable = || check("evidence_http_read_failed", "io");
    let invalid = || check("evidence_http_report_invalid", "input");
    unreadable();
    fs::write(&path, b"\xff").unwrap();
    unreadable();
    fs::write(&path, r#"{"kind":"private-value"}"#).unwrap();
    invalid();
    fs::write(&path, TIMING.replace("\"GET\"", "\"private-method\"")).unwrap();
    assert!(invalid().contains("connections[0]"));
    fs::write(
        &path,
        TIMING.replace("\"incomplete\": false", "\"incomplete\": true"),
    )
    .unwrap();
    assert!(invalid().contains("coverage"));
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    unreadable();
    #[cfg(unix)]
    {
        let target = sandbox.path("regular");
        fs::write(&target, TIMING).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        unreadable();
    }
    assert_runtime_roots_absent(&sandbox);
}
