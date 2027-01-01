use super::*;
use gewyvern::evidence::memcached::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

#[path = "memcached_matrix.rs"]
mod matrix;

const BACKEND: &str = include_str!("../../docs/fixtures/memcached-evidence-backend-synthetic.json");
const GAPS: &str = include_str!("../../docs/fixtures/memcached-evidence-gaps-synthetic.json");
const MULTIGET: &str =
    include_str!("../../docs/fixtures/memcached-evidence-multiget-synthetic.json");
const PIPELINE: &str =
    include_str!("../../docs/fixtures/memcached-evidence-pipeline-synthetic.json");
const REUSE: &str = include_str!("../../docs/fixtures/memcached-evidence-reuse-synthetic.json");
const UNRESOLVED: &str =
    include_str!("../../docs/fixtures/memcached-evidence-unresolved-synthetic.json");

fn report(sandbox: &Sandbox, json: bool) -> Output {
    report_with_args(sandbox, if json { &["--json"] } else { &[] })
}

fn report_with_args(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .gewyvern_command()
        .env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "memcached", "--report"])
        .arg(sandbox.path("private-report"))
        .args(args)
        .output()
        .unwrap()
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
            REUSE,
            0,
            &[
                "set: stored (status 0) request@1",
                "stat: complete (status 0) request@6 entries 19",
            ][..],
        ),
        (
            MULTIGET,
            0,
            &[
                "getq: no reply observed; GETK reply @5",
                "getq: hit (status 0) request@6",
                "misses: 1",
            ][..],
        ),
        (
            UNRESOLVED,
            3,
            &[
                "unmatched reply",
                "ambiguous reply",
                "pending: 3",
                "ambiguous requests: 2",
            ][..],
        ),
        (
            GAPS,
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
        assert!(!text.contains("Client comparison:"));
        for snippet in snippets {
            assert!(text.contains(snippet), "{snippet}: {text}");
        }
        let result: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(result["schema_version"], 1);
        assert_eq!(result["kind"], "memcached_evidence");
        assert!(result.get("completion_check").is_none());
        assert_eq!(result, json!(diagnose(input).unwrap()));
        assert_eq!(fs::read_to_string(path).unwrap(), input);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_counts_only_unique_replies_not_silence_or_stat_entries() {
    let sandbox = Sandbox::new("memcached-client");
    let path = sandbox.path("private-report");
    let empty = r#"{"schema_version":1,"kind":"memcached_binary_exchange_trace","connections":[]}"#;
    for (raw, client, observed, silent, relation, assessment, exit) in [
        // Two hits, three errors, one miss and two NOOPs. Two quiet requests stay silent.
        (PIPELINE, 8_u64, 8, 2, "equal", "observed", 0),
        (PIPELINE, 10, 8, 2, "client_higher", "gaps", 3),
        (MULTIGET, 4, 4, 2, "equal", "observed", 0),
        // Four pairs (including one 19-entry STAT) on the first connection, two on the next.
        (REUSE, 5, 6, 0, "observed_higher", "gaps", 3),
        // Of four replies only the NOOP has a unique owner.
        (UNRESOLVED, 1, 1, 0, "equal", "gaps", 3),
        (empty, 0, 0, 0, "equal", "no_observations", 3),
        (empty, 1, 0, 0, "client_higher", "gaps", 3),
    ] {
        fs::write(&path, raw).unwrap();
        let out = report_with_args(
            &sandbox,
            &["--client-completed", &client.to_string(), "--json"],
        );
        // Keep the original report as a baseline only for unrelated fields.
        let mut expected = json!(diagnose(raw).unwrap());
        expected["exchange_summary"]["paired_replies"] = json!(observed);
        expected["exchange_summary"]["quiet_without_reply"] = json!(silent);
        expected["assessment"] = json!(assessment);
        evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_preserves_each_kind_of_gap_even_at_equal_counts() {
    let sandbox = Sandbox::new("memcached-client-gaps");
    let mut trace: Value = serde_json::from_str(PIPELINE).unwrap();
    // The SETQ reply arrives after its NOOP boundary. It cannot reclaim request 0.
    let rows = trace["connections"].as_array_mut().unwrap();
    rows[0]["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"reply","operation":"setq","tag":8170401,"status":2}));
    let unresolved: Value = serde_json::from_str(UNRESOLVED).unwrap();
    let events = unresolved["connections"][0]["events"].as_array().unwrap();
    rows.push(json!({"events": &events[..3]})); // Two ADDQs competing for one reply.
    rows.push(json!({"events": &events[5..]})); // SETQ sent after the NOOP request.
    let raw = trace.to_string();
    fs::write(sandbox.path("private-report"), &raw).unwrap();

    let mut expected = json!(diagnose(&raw).unwrap());
    expected["assessment"] = json!("gaps");
    expected["gap_connection_indexes"] = json!([0, 1, 2]);
    expected["totals"]["replies"] = json!(11);
    expected["observations"][0]["exchange"]["unmatched_reply_indexes"] = json!([18]);
    let summary = &mut expected["exchange_summary"];
    summary["paired_replies"] = json!(9);
    summary["quiet_without_reply"] = json!(2);
    summary["unmatched_replies"] = json!(1);
    summary["ambiguous_requests"] = json!(2);
    summary["ambiguous_replies"] = json!(1);
    summary["pending_requests"] = json!(1);
    let plain = report(&sandbox, true);
    assert_eq!(plain.status.code(), Some(3), "{plain:?}");
    assert!(plain.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&plain.stdout).unwrap(),
        expected
    );
    let out = report_with_args(&sandbox, &["--client-completed", "9", "--json"]);
    evidence_cli::assert_compared_json(&out, expected, 9, 9, "equal", 3);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_text_distinguishes_bounded_silence_from_missing_pairs() {
    let sandbox = Sandbox::new("memcached-client-text");
    for (raw, count, detail, snippet) in [
        (
            PIPELINE,
            "10",
            "not a loss count",
            "setq: no reply observed; NOOP reply @9",
        ),
        (REUSE, "5", "not a loss count", "entries 19"),
        (UNRESOLVED, "1", "equal counts", "ambiguous reply"),
    ] {
        fs::write(sandbox.path("private-report"), raw).unwrap();
        let out = report_with_args(&sandbox, &["--client-completed", count]);
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        for part in ["Client comparison:", detail, snippet] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_validates_reply_only_reports_before_rejecting_the_source() {
    let sandbox = Sandbox::new("memcached-client-source");
    let invalid = BACKEND.replace(r#""result":"miss""#, r#""result":"hit""#);
    for (raw, code) in [
        (BACKEND, "evidence_memcached_options_invalid"),
        (GAPS, "evidence_memcached_options_invalid"),
        (invalid.as_str(), "evidence_memcached_report_invalid"),
    ] {
        fs::write(sandbox.path("private-report"), raw).unwrap();
        let out = report_with_args(&sandbox, &["--json", "--client-completed", "10"]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, "input", false, 2);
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
fn preview_preserves_ambiguous_and_quiet_slots_after_repeated_orphans() {
    let sandbox = Sandbox::new("memcached-late-gaps");
    let mut input: Value = serde_json::from_str(UNRESOLVED).unwrap();
    let mut events = Vec::new();
    for tag in 20..26 {
        events.push(json!({"type":"request","operation":"get","tag":tag}));
        events.push(json!({"type":"reply","operation":"get","status":1,"tag":tag+10}));
    }
    events.append(input["connections"][0]["events"].as_array_mut().unwrap());
    input["connections"][0]["events"] = Value::Array(events);
    fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
    let out = report_with_args(&sandbox, &["--client-completed", "1"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for part in [
        "equal counts",
        "events[12] addq: Ambiguous request",
        "events[14]: ambiguous reply",
        "events[18] setq: Pending request",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(text.matches(": unmatched reply").count(), 3);
    assert!(!text.contains("Capture incomplete"));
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
