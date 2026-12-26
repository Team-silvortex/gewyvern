use super::*;
use gewyvern::evidence::memcached::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

#[path = "memcached_matrix.rs"]
mod matrix;

const BACKEND: &str = include_str!("../../docs/fixtures/memcached-evidence-backend-synthetic.json");
const PIPELINE: &str =
    include_str!("../../docs/fixtures/memcached-evidence-pipeline-synthetic.json");

fn report(sandbox: &Sandbox, json: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "memcached", "--report"])
        .arg(sandbox.path("private-report"));
    if json {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn examples_are_content_free_and_read_only_in_both_modes() {
    let sandbox = Sandbox::new("memcached-offline");
    fs::write(sandbox.path("broken"), "not configuration").unwrap();
    let mut v: Value = serde_json::from_str(BACKEND).unwrap();
    v["summary"] = json!({"errors":0,"key":"private","opaque":8170401,"requests":9999});
    let augmented = v.to_string();
    v["connections"] = json!([]);
    let empty = v.to_string();
    for (input, exit, snippets) in [
        (
            augmented.as_str(),
            0,
            &[
                "replies: 10",
                "Errors: 4",
                "peak 8 wire frames",
                "request associations are unknown",
                "setq: error (status 4660)",
                "key bytes 3, value bytes 5",
            ][..],
        ),
        (
            PIPELINE,
            0,
            &[
                "paired replies: 8",
                "quiet replies: 5",
                "6 consecutive requests",
                "setq: no reply observed; NOOP reply @9",
                "incrementq: non_numeric (status 6) request@11",
                "get: miss (status 1) request@12",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/memcached-evidence-reuse-synthetic.json"),
            0,
            &[
                "set: stored (status 0) request@1",
                "stat: complete (status 0) request@6 entries 19",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/memcached-evidence-multiget-synthetic.json"),
            0,
            &[
                "getq: no reply observed; GETK reply @5",
                "getq: hit (status 0) request@6",
                "misses: 1",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/memcached-evidence-unresolved-synthetic.json"),
            3,
            &[
                "unmatched reply",
                "ambiguous reply",
                "pending: 3",
                "ambiguous requests: 2",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/memcached-evidence-gaps-synthetic.json"),
            3,
            &["partial_frame (gap)", "limit_reached (gap)", "1 unanchored"][..],
        ),
        (&empty, 3, &["no replies observed"][..]),
    ] {
        let path = sandbox.path("private-report");
        fs::write(&path, input).unwrap();
        let human = report(&sandbox, false);
        let machine = report(&sandbox, true);
        for output in [&human, &machine] {
            assert_eq!(output.status.code(), Some(exit), "{output:?}");
            assert!(output.stderr.is_empty());
            let text = String::from_utf8_lossy(&output.stdout);
            for hidden in [
                "private",
                "cgroup",
                "817040",
                "49321",
                "socket_cookie",
                "local_port",
                "opaque",
                "\"tag\"",
                "9999",
            ] {
                assert!(!text.contains(hidden), "{hidden}");
            }
        }
        let text = String::from_utf8(human.stdout).unwrap();
        for snippet in snippets {
            assert!(text.contains(snippet), "{snippet}: {text}");
        }
        let result: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(result["schema_version"], 1);
        assert_eq!(result["kind"], "memcached_evidence");
        assert_eq!(result, json!(diagnose(input).unwrap()));
        assert_eq!(fs::read_to_string(path).unwrap(), input);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn documented_example_preserves_the_error_without_inventing_a_write() {
    let sandbox = Sandbox::new("memcached-docs");
    let example = include_str!("../../docs/memcached-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    fs::write(sandbox.path("private-report"), example).unwrap();
    let out = report(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty());
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["exchange_summary"]["requests"], 3);
    assert_eq!(data["totals"]["replies"], 2);
    assert_eq!(data["totals"]["quiet_errors"], 1);
    assert!(data["totals"]["by_operation"].get("setq").is_none());
    let row = &data["observations"][0];
    assert_eq!(row["replies"][0]["request_index"], 1);
    assert_eq!(row["replies"][0]["result"], "key_exists");
    assert_eq!(row["exchange"]["requests"][0]["boundary"]["reply_index"], 4);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn help_and_option_errors_are_available_before_bootstrap() {
    evidence_cli::assert_report_options("memcached");
}

#[test]
fn input_errors_are_atomic_and_do_not_repeat_private_fields() {
    let sandbox = Sandbox::new("memcached-input");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let out = report(&sandbox, true);
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, category, false, 2);
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(!text.contains("private") && !text.contains("817040"));
        text
    };
    let io = || check("evidence_memcached_read_failed", "io");
    let invalid = || check("evidence_memcached_report_invalid", "input");
    io();
    fs::write(&path, b"\xff").unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for body in [
        BACKEND.replace("\"getq\"", "\"private-key\""),
        BACKEND.replace("\"entries\":2", "\"entries\":2,\"name\":\"private-stat\""),
        PIPELINE.replace(
            "\"tag\":8170401",
            "\"tag\":8170401,\"value\":\"private-value\"",
        ),
        PIPELINE.replace("\"status\":6", "\"status\":6,\"message\":\"private-error\""),
    ] {
        fs::write(&path, body).unwrap();
        invalid();
        let out = report(&sandbox, false);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    }
    let mut v: Value = serde_json::from_str(PIPELINE).unwrap();
    v["connections"][0]["events"][17]["value_bytes"] = json!(0);
    fs::write(&path, v.to_string()).unwrap();
    assert!(invalid().contains("connections[0].events[17]"));
    #[cfg(unix)]
    {
        let target = sandbox.path("real");
        fs::write(&target, BACKEND).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn late_errors_and_pending_commands_survive_the_example_limit() {
    let sandbox = Sandbox::new("memcached-tail");
    let mut v: Value = serde_json::from_str(PIPELINE).unwrap();
    let mut rows = vec![v["connections"][0].clone(); 63];
    rows.push(json!({"events":[
        {"type":"request","operation":"addq","tag":2},
        {"type":"reply","operation":"addq","tag":2,"status":5},
        {"type":"request","operation":"get","tag":3}
    ]}));
    // Keep many healthy rows ahead of the only error.
    for row in &mut rows[..63] {
        row["events"] = json!([
            {"type":"request","operation":"noop","tag":0},
            {"type":"reply","operation":"noop","tag":0,"status":0}
        ]);
    }
    v["connections"] = Value::Array(rows);
    fs::write(sandbox.path("private-report"), v.to_string()).unwrap();
    let out = report(&sandbox, false);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("connections[63].events[1] addq: not_stored (status 5) request@0"));
    assert!(text.contains("connections[63].events[2] get: Pending request"));
    assert_eq!(text.matches("noop: ok").count(), 4);
    assert_runtime_roots_absent(&sandbox);
}
