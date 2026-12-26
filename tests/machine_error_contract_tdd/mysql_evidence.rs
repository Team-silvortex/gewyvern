use super::*;
use gewyvern::evidence::mysql::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

#[path = "mysql_matrix.rs"]
mod matrix;

const BACKEND: &str = include_str!("../../docs/fixtures/mysql-evidence-backend-synthetic.json");
const PREPARED: &str = include_str!("../../docs/fixtures/mysql-evidence-prepared-synthetic.json");
const RECOVERY: &str = include_str!("../../docs/fixtures/mysql-evidence-recovery-synthetic.json");

fn report(sandbox: &Sandbox, json: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "mysql", "--report"])
        .arg(sandbox.path("private-report"));
    if json {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn reports_are_read_only_and_only_expose_observed_metadata() {
    let sandbox = Sandbox::new("mysql-offline");
    fs::write(sandbox.path("broken"), "not a config").unwrap();
    let mut backend: Value = serde_json::from_str(BACKEND).unwrap();
    backend["summary"] = json!({"sql":"private", "errors": 0, "statement_id":71564801});
    let modified = backend.to_string();
    backend["connections"] = json!([]);
    let empty = backend.to_string();
    for (input, exit, snippets) in [
        (
            modified.as_str(),
            0,
            &[
                "Backend only: 1 NULL, 1 empty",
                "Errors: 3",
                "Command ERR 1045/28000",
                "Authentication ERR 1045/28000",
            ][..],
        ),
        (
            PREPARED,
            0,
            &[
                "prepared: 2",
                "linked executes: 3",
                "StmtReset prepare@0",
                "NoResponseExpected",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/mysql-evidence-multiple-synthetic.json"),
            0,
            &[
                "with multiple complete sets: 2",
                "Binary(0)/Ok+more",
                "Text(0)/Eof+more",
            ][..],
        ),
        (
            RECOVERY,
            0,
            &[
                "errors after MORE_RESULTS: 2",
                "later success: @19",
                "request@6 part[1]",
                "@21 IN_TRANS=true AUTOCOMMIT=true",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/mysql-evidence-pending-synthetic.json"),
            3,
            &[
                "awaiting NextResult",
                "awaiting MetadataEnd",
                "awaiting RowOrEnd",
                "no matching preparation",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/mysql-evidence-gaps-synthetic.json"),
            3,
            &["unsupported_type", "partial_frame", "1 unanchored"][..],
        ),
        (empty.as_str(), 3, &["no events observed"][..]),
    ] {
        let path = sandbox.path("private-report");
        fs::write(&path, input).unwrap();
        let human = report(&sandbox, false);
        let machine = report(&sandbox, true);
        for out in [&human, &machine] {
            assert_eq!(out.status.code(), Some(exit), "{out:?}");
            assert!(out.stderr.is_empty());
            let stdout = String::from_utf8_lossy(&out.stdout);
            for private in [
                "private",
                "local_port",
                "socket_cookie",
                "49321",
                "8170401",
                "cgroup",
                "statement_id",
                "71564801",
            ] {
                assert!(!stdout.contains(private), "{private}");
            }
        }
        let text = String::from_utf8(human.stdout).unwrap();
        for snippet in snippets {
            assert!(text.contains(snippet), "{snippet}: {text}");
        }
        let data: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(data["kind"], "mysql_evidence");
        assert_eq!(data["schema_version"], 1);
        assert_eq!(data, json!(diagnose(input).unwrap()));
        assert_eq!(fs::read_to_string(&path).unwrap(), input);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn documented_trace_runs_and_a_late_error_is_not_hidden_by_idle_connections() {
    let sandbox = Sandbox::new("mysql-doc-example");
    let example = include_str!("../../docs/mysql-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let path = sandbox.path("private-report");
    fs::write(&path, example).unwrap();
    let machine = report(&sandbox, true);
    assert!(machine.status.success());
    let result: Value = serde_json::from_slice(&machine.stdout).unwrap();
    assert_eq!(result["exchange_summary"]["linked_executes"], 1);
    assert_eq!(
        result["observations"][0]["errors"][0]["next_status"]["event_index"],
        5
    );
    let mut v: Value = serde_json::from_str(example).unwrap();
    let mut rows = vec![
        json!({"deprecate_eof":true, "events":[{"type":"query"},{"type":"ok","status_flags":2}]});
        63
    ];
    rows.push(v["connections"][0].take());
    v["connections"] = Value::Array(rows);
    fs::write(&path, v.to_string()).unwrap();
    let out = report(&sandbox, false);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success());
    assert!(text.contains("connections[63].events[3] Command ERR 1064/42000"));
    assert!(text.contains("connections[63].events[2] StmtExecute prepare@0: Error"));
    assert!(text.contains("later success: @5"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn a_late_open_reply_survives_the_example_limits() {
    let sandbox = Sandbox::new("mysql-priority");
    let mut events = Vec::new();
    for _ in 0..9 {
        events.push(json!({"type":"query"}));
        events.push(json!({"type":"error","errno":1,"sqlstate_bucket":"other"}));
    }
    events.push(json!({"type":"query"}));
    events.extend(std::iter::repeat_n(
        json!({"type":"ok","status_flags":10}),
        9,
    ));
    let input = json!({
        "schema_version":1, "kind":"mysql_classic_exchange_trace",
        "connections":[{"deprecate_eof":true,"events":events}]
    });
    fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
    let out = report(&sandbox, false);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("events[18] Query: Pending awaiting NextResult"),
        "{text}"
    );
    assert!(text.contains("... @27:Ok+more"), "{text}");
    assert_eq!(text.matches(" Query: ").count(), 8);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn help_and_options_do_not_open_reports_or_echo_private_paths() {
    let sandbox = Sandbox::new("mysql-options");
    for args in [
        &["--help"][..],
        &["evidence", "-h"],
        &["evidence", "mysql", "--help"],
    ] {
        let out = sandbox.gewyvern_command().args(args).output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        assert!(String::from_utf8_lossy(&out.stdout).contains("gewyvern evidence mysql --report"));
    }
    for args in [
        &[][..],
        &["--report"],
        &["--report", ""],
        &["--report", "--tcp"],
        &["--report", "private-file", "--report", "another"],
        &["--report", "private-file", "--json"],
        &["--help"],
    ] {
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", "mysql", "--json"])
            .args(args)
            .output()
            .unwrap();
        assert_machine_error(&out, "evidence_mysql_options_invalid", "input", false, 2);
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn contradictory_traces_fail_atomically_without_disclosing_input() {
    let sandbox = Sandbox::new("mysql-invalid");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let result = report(&sandbox, true);
        assert!(result.stdout.is_empty());
        assert_machine_error(&result, code, category, false, 2);
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(!error.contains("private"));
        error
    };
    let invalid = || check("evidence_mysql_report_invalid", "input");
    let io = || check("evidence_mysql_read_failed", "io");
    io();
    fs::write(&path, b"\xff").unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for body in [
        PREPARED.replace(
            "\"stmt_prepare\"",
            "\"stmt_prepare\",\"sql\":\"private-text\"",
        ),
        RECOVERY.replace("\"42000\"", "\"private-error\""),
        BACKEND.replace("\"authentication\"", "\"private-phase\""),
    ] {
        fs::write(&path, body).unwrap();
        invalid();
        let plain = report(&sandbox, false);
        assert_eq!(plain.status.code(), Some(2));
        assert!(plain.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&plain.stderr).contains("private"));
    }
    let mut v: Value = serde_json::from_str(RECOVERY).unwrap();
    v["connections"][1]["events"][4] = json!({"type":"text_row"});
    fs::write(&path, v.to_string()).unwrap();
    assert!(invalid().contains("connections[1].events[4]"));
    #[cfg(unix)]
    {
        let target = sandbox.path("file");
        fs::write(&target, BACKEND).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}
