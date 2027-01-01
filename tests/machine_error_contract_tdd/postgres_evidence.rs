use super::*;
use gewyvern::evidence::postgres::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

const BACKEND: &str = include_str!("../../docs/fixtures/postgres-evidence-backend-synthetic.json");
const EXTENDED: &str =
    include_str!("../../docs/fixtures/postgres-evidence-extended-synthetic.json");
const PENDING: &str = include_str!("../../docs/fixtures/postgres-evidence-pending-synthetic.json");
const RECOVERY: &str =
    include_str!("../../docs/fixtures/postgres-evidence-recovery-synthetic.json");

fn report(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .gewyvern_command()
        .env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "postgres", "--report"])
        .arg(sandbox.path("private-report"))
        .args(args)
        .output()
        .unwrap()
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
            PENDING,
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
        let human = report(&sandbox, &[]);
        let machine = report(&sandbox, &["--json"]);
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
        assert!(!text.contains("Client comparison:"));
        for snippet in snippets {
            assert!(text.contains(snippet), "{snippet}");
        }
        let data: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(data["kind"], "postgres_evidence");
        assert_eq!(data["schema_version"], 1);
        assert!(data.get("completion_check").is_none());
        assert_eq!(data, json!(diagnose(input).unwrap()));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_counts_only_cycles_with_a_linked_ready() {
    let sandbox = Sandbox::new("postgres-client");
    let path = sandbox.path("private-report");
    fs::write(sandbox.path("broken"), "not a config").unwrap();
    // Two statement replies share one simple cycle. The Execute reply alone
    // does not finish the extended cycle, even after Sync.
    let mut trace = json!({
        "schema_version": 1, "kind": "postgres_v3_exchange_trace",
        "connections": [{"events": [
            {"type":"ready","state":"I"},
            {"type":"query"}, {"type":"command_complete"}, {"type":"command_complete"},
            {"type":"ready","state":"T"},
            {"type":"execute"}, {"type":"sync"}, {"type":"command_complete"}
        ]}]
    });
    let open = trace.to_string();
    trace["connections"][0]["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"ready","state":"I"}));
    let closed = trace.to_string();
    let empty = r#"{"schema_version":1,"kind":"postgres_v3_exchange_trace","connections":[]}"#;
    for (raw, client, observed, relation, assessment, exit) in [
        (open.as_str(), 1, 1, "equal", "gaps", 3),
        (closed.as_str(), 2, 2, "equal", "observed", 0),
        (closed.as_str(), 1, 2, "observed_higher", "gaps", 3),
        // Seven cycles across two connections, including three ErrorReady
        // cycles, two of which end in a failed transaction.
        (RECOVERY, 7, 7, "equal", "observed", 0),
        (RECOVERY, u64::MAX, 7, "client_higher", "gaps", 3),
        // Only the empty Sync on the third connection received its Ready.
        (PENDING, 1, 1, "equal", "gaps", 3),
        (PENDING, 3, 1, "client_higher", "gaps", 3),
        (empty, 0, 0, "equal", "no_observations", 3),
        (empty, 1, 0, "client_higher", "gaps", 3),
    ] {
        fs::write(&path, raw).unwrap();
        let out = report(
            &sandbox,
            &["--client-completed", &client.to_string(), "--json"],
        );
        let mut expected = json!(diagnose(raw).unwrap());
        expected["assessment"] = json!(assessment);
        evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn empty_query_cannot_claim_a_second_response_before_ready() {
    let sandbox = Sandbox::new("postgres-empty-boundary");
    let path = sandbox.path("private-report");
    let mut trace = json!({
        "schema_version":1, "kind":"postgres_v3_exchange_trace",
        "connections":[{"events":[
            {"type":"ready","state":"I"}, {"type":"query"}, {"type":"query"},
            {"type":"empty_query_response"}, {"type":"ready","state":"I"},
            {"type":"command_complete"}, {"type":"ready","state":"I"}
        ]}]
    });
    let args = ["--client-completed", "2", "--json"];
    fs::write(&path, trace.to_string()).unwrap();
    let out = report(&sandbox, &args);
    assert_eq!(out.status.code(), Some(0), "{out:?}");

    // The first query already answered empty; the second cannot answer before Ready.
    let events = trace["connections"][0]["events"].as_array_mut().unwrap();
    events.insert(
        4,
        json!({"type":"error_response","sqlstate_bucket":"22012"}),
    );
    fs::write(&path, trace.to_string()).unwrap();
    let out = report(&sandbox, &args);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty());
    assert_machine_error(&out, "evidence_postgres_report_invalid", "input", false, 2);
    assert!(String::from_utf8_lossy(&out.stderr).contains("connections[0].events[4]"));
}

#[test]
fn client_comparison_text_preserves_failed_transaction_evidence() {
    let sandbox = Sandbox::new("postgres-client-text");
    fs::write(sandbox.path("private-report"), RECOVERY).unwrap();
    for (count, exit) in [("7", 0), ("6", 3), ("9", 3)] {
        let out = report(&sandbox, &["--client-completed", count]);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("Ready(E)@13"));
        assert!(text.contains("inferred skipped: 2"));
        assert!(text.contains("Client comparison:"));
        if exit == 3 {
            assert!(text.contains("not a loss count"), "{text}");
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_rejects_backend_only_after_validating_the_report() {
    let sandbox = Sandbox::new("postgres-client-source");
    let path = sandbox.path("private-report");
    let bad_backend = BACKEND.replace("before_first_ready", "after_first_ready");
    let bad_trace = EXTENDED.replace("parse_complete", "bind_complete");
    for (raw, code) in [
        (BACKEND, "evidence_postgres_options_invalid"),
        (bad_backend.as_str(), "evidence_postgres_report_invalid"),
        (bad_trace.as_str(), "evidence_postgres_report_invalid"),
    ] {
        fs::write(&path, raw).unwrap();
        let out = report(&sandbox, &["--json", "--client-completed", "853920001"]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, "input", false, 2);
        let error = String::from_utf8_lossy(&out.stderr);
        for hidden in ["private", "7164001", "49321", "853920001"] {
            assert!(!error.contains(hidden), "leaked {hidden}");
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn a_closed_error_flood_does_not_hide_the_open_cycle_or_imply_capture_loss() {
    let sandbox = Sandbox::new("postgres-late-gap");
    let mut events = vec![json!({"type":"ready","state":"I"})];
    for _ in 0..10 {
        events.push(json!({"type":"query"}));
        events.push(json!({"type":"error_response","sqlstate_bucket":"other"}));
        events.push(json!({"type":"ready","state":"I"}));
    }
    events.push(json!({"type":"query"}));
    events.push(json!({"type":"command_complete"}));
    let input = json!({"kind":"postgres_v3_exchange_trace","schema_version":1,"connections":[{"events":events}]});
    fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
    let out = report(&sandbox, &["--client-completed", "10"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("connections[0].cycles[10] AwaitingReady"),
        "{text}"
    );
    assert_eq!(text.matches(".cycles[").count(), 8);
    assert!(!text.contains("trace (gap)") && !text.contains("Capture incomplete"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn a_framed_backend_tail_is_not_a_capture_failure_or_a_completed_cycle() {
    let sandbox = Sandbox::new("postgres-ready-gap");
    let mut raw: Value = serde_json::from_str(BACKEND).unwrap();
    let row = &mut raw["connections"][0];
    row["events"] = json!([{"type":"ready","state":"I"},{"type":"data_row"}]);
    raw["connections"] = json!([row]);
    fs::write(sandbox.path("private-report"), raw.to_string()).unwrap();
    let out = report(&sandbox, &[]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("connections[0].events[1]") && text.contains("no subsequent Ready"),
        "{text}"
    );
    assert!(!text.contains("framed (gap)") && !text.contains("Capture incomplete"));
    assert!(!text.contains("cycles["));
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
    let machine = report(&sandbox, &["--json"]);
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
    let out = report(&sandbox, &[]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success());
    assert!(text.contains("connections[63].events[7]: 22012"));
    assert!(text.contains("connections[63].cycles[0] ErrorReady"));
    assert!(text.contains("exit: unobserved"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn help_and_options_do_not_open_reports_or_echo_private_paths() {
    evidence_cli::assert_report_options("postgres");
}

#[test]
fn contradictory_traces_fail_atomically_without_disclosing_input() {
    let sandbox = Sandbox::new("postgres-invalid");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let result = report(&sandbox, &["--json"]);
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
        let plain = report(&sandbox, &[]);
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
