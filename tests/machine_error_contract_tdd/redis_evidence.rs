use super::*;
use gewyvern::evidence::redis::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

const PIPELINE: &str = include_str!("../../docs/fixtures/redis-evidence-pipeline-synthetic.json");
const TIMING: &str = include_str!("../../docs/fixtures/redis-evidence-timing-synthetic.json");

fn run(sandbox: &Sandbox, json_mode: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("invalid-config"))
        .args(["evidence", "redis"]);
    if json_mode {
        cmd.arg("--json");
    }
    cmd.arg("--report")
        .arg(sandbox.path("private-report"))
        .output()
        .unwrap()
}

#[test]
fn reports_are_read_only_and_content_free_in_both_output_modes() {
    let sandbox = Sandbox::new("redis-read-only");
    fs::write(sandbox.path("invalid-config"), "not a config").unwrap();
    let mut empty: Value = serde_json::from_str(TIMING).unwrap();
    empty["connections"] = json!([]);
    let empty = empty.to_string();
    let mut legacy: Value = serde_json::from_str(PIPELINE).unwrap();
    legacy["connections"][0]["replies"][5]
        .as_object_mut()
        .unwrap()
        .remove("error_frames");
    let legacy = legacy.to_string();
    for (input, exit, snippets) in [
        (
            PIPELINE,
            0,
            &[
                "Top-level frames: 10",
                "17 bytes",
                "inside_array",
                "does not prove pipelining",
            ][..],
        ),
        (
            TIMING,
            0,
            &[
                "Serial associations: 8",
                "connections[0].replies[2]: top_level errors=1; GET 750 ns",
                "connections[1].replies[1]: top_level errors=1; request uncorrelated",
                "GET: samples=3, errors=1; ns P50 500 / P95 750 / P99 750",
                "BLPOP 8200 ns",
                "connections[0].replies[4]",
                "request_not_isolated",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/redis-evidence-partial-synthetic.json"),
            3,
            &[
                "partial_frame",
                "unmatched_frames",
                "connections[2].replies[0]",
                "does not prove a timeout",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/redis-evidence-loss-synthetic.json"),
            3,
            &[
                "capture_loss",
                "Serial associations: 0",
                "connections[0].replies[2]: top_level errors=1; request uncorrelated",
                "11 uncorrelated",
                "1 missing cookie",
            ][..],
        ),
        (
            &empty,
            3,
            &["no replies observed", "Serial associations: 0"][..],
        ),
        (
            &legacy,
            3,
            &["saved arrays lack error counts", "unknown"][..],
        ),
    ] {
        let mut saved: Value = serde_json::from_str(input).unwrap();
        saved["summary"] =
            json!({"key":"private-key","value":"private-value","error":"private-message"});
        fs::write(sandbox.path("private-report"), saved.to_string()).unwrap();
        let text = run(&sandbox, false);
        let machine = run(&sandbox, true);
        for output in [&text, &machine] {
            assert_eq!(output.status.code(), Some(exit), "{output:?}");
            assert!(output.stderr.is_empty());
            let stdout = String::from_utf8_lossy(&output.stdout);
            for private in [
                "private",
                "socket_cookie",
                "8403500",
                "local_port",
                "53101",
                "cgroup",
            ] {
                assert!(!stdout.contains(private), "{private}");
            }
        }
        for expected in snippets {
            assert!(
                String::from_utf8_lossy(&text.stdout).contains(expected),
                "{expected}"
            );
        }
        let result: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(result["kind"], "redis_evidence");
        assert_eq!(result["schema_version"], 1);
        assert_eq!(result, json!(diagnose(input).unwrap()));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn help_is_discoverable_and_invalid_options_fail_before_any_reads() {
    let sandbox = Sandbox::new("redis-help");
    for args in [
        &["--help"][..],
        &["evidence", "--help"],
        &["evidence", "redis", "-h"],
    ] {
        let out = sandbox.gewyvern_command().args(args).output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        assert!(String::from_utf8_lossy(&out.stdout).contains("gewyvern evidence redis --report"));
    }
    for args in [
        &[][..],
        &["--report"],
        &["--report", ""],
        &["--report", "--json"],
        &["--tcp", "private-path"],
        &["--report", "private-path", "--json"],
        &["--report", "x", "--report", "x"],
        &["--report", "x", "extra"],
        &["--help"],
    ] {
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", "redis", "--json"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, "evidence_redis_options_invalid", "input", false, 2);
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-path"));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn input_errors_never_reprint_private_paths_or_report_contents() {
    let sandbox = Sandbox::new("redis-invalid");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let out = run(&sandbox, true);
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, category, false, 2);
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(!message.contains("private"));
        message
    };
    let io = || check("evidence_redis_read_failed", "io");
    let invalid = || check("evidence_redis_report_invalid", "input");
    io();
    fs::write(&path, b"\xff").unwrap();
    io();
    fs::write(
        &path,
        PIPELINE.replace("\"error\"", "\"error\", \"message\":\"private-value\""),
    )
    .unwrap();
    invalid();
    fs::write(&path, TIMING.replace("\"GET\"", "\"private-command\"")).unwrap();
    assert!(invalid().contains("connections[0]"));
    fs::write(
        &path,
        PIPELINE.replace("\"incomplete\": false", "\"incomplete\": true"),
    )
    .unwrap();
    assert!(invalid().contains("coverage"));
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    #[cfg(unix)]
    {
        let target = sandbox.path("source");
        fs::write(&target, TIMING).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}
