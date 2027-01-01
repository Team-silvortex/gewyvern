use super::*;
use gewyvern::evidence::redis::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

const PIPELINE: &str = include_str!("../../docs/fixtures/redis-evidence-pipeline-synthetic.json");
const TIMING: &str = include_str!("../../docs/fixtures/redis-evidence-timing-synthetic.json");
const PARTIAL: &str = include_str!("../../docs/fixtures/redis-evidence-partial-synthetic.json");
const LOSS: &str = include_str!("../../docs/fixtures/redis-evidence-loss-synthetic.json");

fn run(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .gewyvern_command()
        .env("GEWY_CONFIG_FILE", sandbox.path("invalid-config"))
        .args(["evidence", "redis"])
        .args(args)
        .arg("--report")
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
            PARTIAL,
            3,
            &[
                "partial_frame",
                "unmatched_frames",
                "connections[2].replies[0]",
                "does not prove a timeout",
            ][..],
        ),
        (
            LOSS,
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
        let text = run(&sandbox, &[]);
        let machine = run(&sandbox, &["--json"]);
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
        assert!(!String::from_utf8_lossy(&text.stdout).contains("Client comparison:"));
        for expected in snippets {
            assert!(
                String::from_utf8_lossy(&text.stdout).contains(expected),
                "{expected}"
            );
        }
        let result: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(result["kind"], "redis_evidence");
        assert_eq!(result["schema_version"], 1);
        assert!(result.get("completion_check").is_none());
        assert_eq!(result, json!(diagnose(input).unwrap()));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_counts_only_serial_pairs_including_error_replies() {
    let sandbox = Sandbox::new("redis-client");
    let path = sandbox.path("private-report");
    let mut doc: Value = serde_json::from_str(TIMING).unwrap();
    doc["connections"].as_array_mut().unwrap().truncate(1);
    doc["timing_summary"] = json!({"elapsed_ns":{"samples": 99}});
    doc["completion_check"] = json!({"observed_completed": 99, "relation":"equal"});
    let serial = doc.to_string();
    doc["connections"][0]["timing"] = json!({"status":"unavailable","reason":"unmatched_frames"});
    let unmatched = doc.to_string();
    doc["connections"] = json!([]);
    let empty = doc.to_string();
    // Remove the unmatched replies so only the partial frame causes a gap.
    let mut partial: Value = serde_json::from_str(PARTIAL).unwrap();
    partial["connections"].as_array_mut().unwrap().remove(1);
    let partial = partial.to_string();

    for (raw, client, observed, relation, assessment, exit) in [
        // Eight pairs include one GET error. Three non-isolated replies add no pairs.
        (serial.as_str(), 8, 8, "equal", "observed", 0),
        (serial.as_str(), 7, 8, "observed_higher", "gaps", 3),
        (serial.as_str(), u64::MAX, 8, "client_higher", "gaps", 3),
        (TIMING, 8, 8, "equal", "gaps", 3),
        (unmatched.as_str(), 0, 0, "equal", "gaps", 3),
        (partial.as_str(), 1, 1, "equal", "gaps", 3),
        (LOSS, 0, 0, "equal", "gaps", 3),
        (empty.as_str(), 0, 0, "equal", "no_observations", 3),
    ] {
        fs::write(&path, raw).unwrap();
        let out = run(
            &sandbox,
            &["--client-completed", &client.to_string(), "--json"],
        );
        let mut expected = json!(diagnose(raw).unwrap());
        assert_eq!(
            expected["timing_summary"]["elapsed_ns"]["samples"],
            observed
        );
        expected["assessment"] = json!(assessment);
        evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }

    fs::write(&path, &serial).unwrap();
    for (client, exit) in [("8", 0), ("7", 3)] {
        let out = run(&sandbox, &["--client-completed", client]);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("Serial associations: 8"));
        assert!(text.contains("top_level errors=1; GET 750 ns"));
        assert!(text.contains("Client comparison:"));
        assert!(!text.contains("saved arrays lack error counts"));
        if exit == 3 {
            assert!(text.contains("not a loss count"));
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn serial_comparison_requires_room_for_the_first_completion() {
    let sandbox = Sandbox::new("redis-serial-prefix");
    let mut doc: Value = serde_json::from_str(TIMING).unwrap();
    doc["connections"].as_array_mut().unwrap().truncate(1);
    let row = &mut doc["connections"][0];
    row["server_payload_segments"] = json!(2);
    row["max_replies_per_segment"] = json!(1);
    row["replies"] = json!([{"type":"bulk_string","bytes":65485}, {"type":"null_bulk"}]);
    row["timing"]["samples"] = json!([
        {"reply_index":0,"command":"GET","elapsed_ns":300},
        {"reply_index":1,"command":"GET","elapsed_ns":500}
    ]);
    let args = ["--client-completed", "2", "--json"];
    fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
    let out = run(&sandbox, &args);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["completion_check"]["observed_completed"], 2);

    // With ten framing bytes, one extra byte forces both completions into segment two.
    doc["connections"][0]["replies"][0]["bytes"] = json!(65486);
    fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
    let out = run(&sandbox, &args);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty());
    assert_machine_error(&out, "evidence_redis_report_invalid", "input", false, 2);
}

#[test]
fn uncertain_timing_does_not_locate_a_capture_fault() {
    let sandbox = Sandbox::new("redis-uncertain");
    let path = sandbox.path("private-report");
    let mut raw: Value = serde_json::from_str(TIMING).unwrap();
    raw["connections"][1]["timing"]["reason"] = json!("uncertain_stream");
    for incomplete in [false, true] {
        raw["incomplete"] = json!(incomplete);
        fs::write(&path, raw.to_string()).unwrap();
        let out = run(&sandbox, &["--client-completed", "8"]);
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("connections[1]: timing unavailable (uncertain_stream)"));
        assert_eq!(
            text.contains("Capture incomplete: no specific affected connection confirmed."),
            incomplete,
            "{text}"
        );
        assert!(
            !text.contains("counters only") && !text.contains("(gap)"),
            "{text}"
        );
        let out = run(&sandbox, &["--client-completed", "8", "--json"]);
        let data: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(data["incomplete"], incomplete);
        assert_eq!(data["gap_connection_indexes"], json!([]));
        assert_eq!(
            data["timing_summary"]["unavailable_connection_indexes"],
            json!([1])
        );
        assert_eq!(data["completion_check"]["relation"], "equal");
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_rejects_reply_only_reports_without_masking_invalid_input() {
    let sandbox = Sandbox::new("redis-client-input");
    let path = sandbox.path("private-report");
    let invalid = PIPELINE.replace("\"incomplete\": false", "\"incomplete\": true");
    let options = "evidence_redis_options_invalid";
    for (raw, count, code) in [
        (TIMING, "private-count", options),
        (PIPELINE, "853920001", options),
        (
            invalid.as_str(),
            "853920001",
            "evidence_redis_report_invalid",
        ),
    ] {
        fs::write(&path, raw).unwrap();
        let out = run(&sandbox, &["--json", "--client-completed", count]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, "input", false, 2);
        let error = String::from_utf8_lossy(&out.stderr);
        for hidden in ["private", count, "8403500", "53101"] {
            assert!(!error.contains(hidden), "leaked {hidden}");
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn help_is_discoverable_and_invalid_options_fail_before_any_reads() {
    evidence_cli::assert_report_options("redis");
}

#[test]
fn input_errors_never_reprint_private_paths_or_report_contents() {
    let sandbox = Sandbox::new("redis-invalid");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let out = run(&sandbox, &["--json"]);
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
