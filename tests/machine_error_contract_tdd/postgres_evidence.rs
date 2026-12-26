use super::*;
use gewyvern::evidence::postgres::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

const BACKEND: &str = include_str!("../../docs/fixtures/postgres-evidence-backend-synthetic.json");
const EXTENDED: &str =
    include_str!("../../docs/fixtures/postgres-evidence-extended-synthetic.json");
const RECOVERY: &str =
    include_str!("../../docs/fixtures/postgres-evidence-recovery-synthetic.json");

fn report(sandbox: &Sandbox, json_mode: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "postgres", "--report"])
        .arg(sandbox.path("private-report"));
    if json_mode {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn no_network_or_runtime_setup_needed_for_either_input_contract() {
    let sandbox = Sandbox::new("postgres-offline");
    fs::write(sandbox.path("broken"), "not a config").unwrap();
    let mut backend: Value = serde_json::from_str(BACKEND).unwrap();
    backend["summary"] = json!({"sql":"private-sql","errors":0,"cycles":["private-query"]});
    let modified = backend.to_string();
    backend["connections"] = json!([]);
    let empty = backend.to_string();
    for (input, exit, snippets) in [
        (
            modified.as_str(),
            0,
            &["Backend only", "Errors: 3", "Sync are not observed"][..],
        ),
        (
            EXTENDED,
            0,
            &[
                "Execute:Suspended",
                "Execute:Completed",
                "Sync@16",
                "portal suspensions: 1",
            ][..],
        ),
        (
            RECOVERY,
            0,
            &[
                "inferred skipped: 2",
                "Sync@6",
                "Ready(E)@13",
                "error@6 during Sync",
                "observed exits: 1",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/postgres-evidence-pending-synthetic.json"),
            3,
            &["1 missing Sync", "1 awaiting Ready", "UnansweredAfterError"][..],
        ),
        (
            include_str!("../../docs/fixtures/postgres-evidence-gaps-synthetic.json"),
            3,
            &["unsupported_type", "partial_frame", "55P03"][..],
        ),
        (empty.as_str(), 3, &["no events observed"][..]),
    ] {
        fs::write(sandbox.path("private-report"), input).unwrap();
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
                "7164001",
                "cgroup",
            ] {
                assert!(!stdout.contains(private), "{private}");
            }
        }
        let text = String::from_utf8(human.stdout).unwrap();
        for snippet in snippets {
            assert!(text.contains(snippet), "{snippet}");
        }
        let data: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(data["kind"], "postgres_evidence");
        assert_eq!(data["schema_version"], 1);
        assert_eq!(data, json!(diagnose(input).unwrap()));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn documented_trace_runs_and_a_late_error_is_not_hidden_by_idle_connections() {
    let sandbox = Sandbox::new("postgres-doc-example");
    let example = include_str!("../../docs/postgres-evidence.md")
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
    assert_eq!(result["exchange_summary"]["errors_with_sync_and_ready"], 1);
    assert_eq!(result["totals"]["left_failed_state"], 0);
    let mut v: Value = serde_json::from_str(example).unwrap();
    let mut rows = vec![
        json!({"events":[{"type":"ready","state":"I"},{"type":"sync"},{"type":"ready","state":"I"}]});
        63
    ];
    rows.push(v["connections"][0].take());
    v["connections"] = Value::Array(rows);
    fs::write(&path, v.to_string()).unwrap();
    let out = report(&sandbox, false);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success());
    assert!(text.contains("connections[63].events[7]: 22012"));
    assert!(text.contains("connections[63].cycles[0] ErrorReady"));
    assert!(text.contains("exit: unobserved"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn help_and_options_do_not_open_reports_or_echo_private_paths() {
    let sandbox = Sandbox::new("postgres-options");
    for args in [
        &["--help"][..],
        &["evidence", "-h"],
        &["evidence", "postgres", "--help"],
    ] {
        let out = sandbox.gewyvern_command().args(args).output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("gewyvern evidence postgres --report")
        );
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
            .args(["evidence", "postgres", "--json"])
            .args(args)
            .output()
            .unwrap();
        assert_machine_error(&out, "evidence_postgres_options_invalid", "input", false, 2);
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn contradictory_traces_fail_atomically_without_disclosing_input() {
    let sandbox = Sandbox::new("postgres-invalid");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let result = report(&sandbox, true);
        assert!(result.stdout.is_empty());
        assert_machine_error(&result, code, category, false, 2);
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(!error.contains("private"));
        error
    };
    let invalid = || check("evidence_postgres_report_invalid", "input");
    let io = || check("evidence_postgres_read_failed", "io");
    io();
    fs::write(&path, b"\xff").unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for body in [
        EXTENDED.replace("\"parse\"", "\"parse\",\"sql\":\"private-text\""),
        RECOVERY.replace("\"22012\"", "\"private-error\""),
        BACKEND.replace("\"before_first_ready\"", "\"private-phase\""),
    ] {
        fs::write(&path, body).unwrap();
        invalid();
        let plain = report(&sandbox, false);
        assert_eq!(plain.status.code(), Some(2));
        assert!(plain.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&plain.stderr).contains("private"));
    }
    let mut v: Value = serde_json::from_str(RECOVERY).unwrap();
    v["connections"][1]["events"][8] = json!({"type":"parse_complete"});
    fs::write(&path, v.to_string()).unwrap();
    assert!(invalid().contains("connections[1].events[8]"));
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
