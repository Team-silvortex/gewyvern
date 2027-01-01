use super::*;
use gewyvern::evidence::http::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

const PREFIX: &str = include_str!("../../docs/fixtures/http-evidence-prefix-synthetic.json");
const SEQUENCE: &str = include_str!("../../docs/fixtures/http-evidence-sequence-synthetic.json");
const TIMING: &str = include_str!("../../docs/fixtures/http-evidence-timing-synthetic.json");
const ROLLING: &str = include_str!("../../docs/fixtures/http-evidence-rolling-synthetic.json");

fn empty_timing() -> String {
    let mut empty: Value = serde_json::from_str(TIMING).unwrap();
    empty["connections"] = json!([]);
    empty.to_string()
}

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
    let empty = empty_timing();
    for (input, exit, snippets) in [
        (
            PREFIX,
            0,
            &[
                "Verified status prefixes: 2",
                "not complete responses",
                "does not pair requests",
            ][..],
        ),
        (
            SEQUENCE,
            3,
            &["2 interim, 4 final", "connections[2]", "current chunk only"][..],
        ),
        (
            TIMING,
            0,
            &[
                "P50 9ms / P95 75ms / P99 75ms",
                "GET 503 in 75ms",
                "connections[0].transactions[1]",
                "not a root cause",
            ][..],
        ),
        (
            ROLLING,
            3,
            &[
                "18 observed completions, including 17 retired",
                "1 completed, 1 pending",
                "Pending requests: 1 without a complete final response",
                "unfinished uploads: 1",
                "open_at_stop",
                "quiet for 50ms",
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
        let report: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert!(report.get("completion_check").is_none());
        assert_eq!(
            report,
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
    evidence_cli::assert_report_options("http");
}

#[test]
fn gap_text_distinguishes_missing_pairs_from_requests_and_never_guesses_a_cause() {
    let sandbox = Sandbox::new("http-withheld");
    let path = sandbox.path("private-report");
    let mut input: Value = serde_json::from_str(TIMING).unwrap();
    input["incomplete"] = json!(true);
    input["connections"][1]["outcome"] = json!("sequence_discontinuity");
    input["connections"][1]["transactions"] = json!([]);
    input["timing_summary"] = json!({"coverage":{"by_outcome":{"private-label":2}}});
    let render = |doc: &Value| {
        fs::write(&path, doc.to_string()).unwrap();
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", "http", "--report"])
            .arg(&path)
            .args(["--client-completed", "4"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        for part in [
            "3 completed, 0 pending",
            "client higher by 1 (not a loss count)",
            "Connections with pairing withheld: 1",
            "Gap at connections[1]: sequence_discontinuity",
            "Saved summary mismatch: timing_summary.coverage.by_outcome",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        for hidden in ["private-label", "853920002", "Pending requests:"] {
            assert!(!text.contains(hidden), "{text}");
        }
        text
    };
    // Older reports did not record the direction or offset.
    assert!(!render(&input).contains("sequence: offset"));
    input["connections"][1]["sequence_context"] = json!({
        "client":{"delta_from_expected":11,"payload_octets":4,"tcp_flags":24,"previous_close_flags":0},
        "server":{"delta_from_expected":-7,"payload_octets":7,"tcp_flags":24,"previous_close_flags":1}
    });
    let text = render(&input);
    assert!(text.contains("Request sequence: offset 11 bytes from expected; 4 payload bytes"));
    assert!(text.contains("Response sequence: offset -7 bytes from expected; 7 payload bytes"));
    assert!(text.contains("Offsets alone do not establish packet loss or retransmission"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn bounded_preview_keeps_evidence_from_late_rows_at_their_original_indexes() {
    let sandbox = Sandbox::new("http-gap-preview");
    let path = sandbox.path("report");
    let mut input: Value = serde_json::from_str(ROLLING).unwrap();
    let mut rows = (0..5)
        .map(|i| {
            json!({
                "socket_cookie":(i+1).to_string(),"local_port":50800+i,
                "outcome":"no_request","first_transaction_index":0,"transactions":[]
            })
        })
        .collect::<Vec<_>>();
    rows.push(input["connections"][0].take());
    rows.push(json!({
        "socket_cookie":"6","local_port":50805,"outcome":"missing_direction","transactions":[]
    }));
    rows.push(json!({
        "socket_cookie":"7","local_port":50806,"outcome":"sequence_discontinuity","transactions":[],
        "sequence_context":{"server":{"delta_from_expected":-8,
            "payload_octets":8,"tcp_flags":24,"previous_close_flags":0}}
    }));
    input["connections"] = json!(rows);
    fs::write(&path, input.to_string()).unwrap();
    let out = sandbox
        .gewyvern_command()
        .args(["evidence", "http", "--report"])
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let gaps = text
        .lines()
        .filter(|line| line.contains("Gap at"))
        .map(str::trim)
        .collect::<Vec<_>>();
    assert_eq!(
        gaps,
        [
            "Gap at connections[0]: no_request",
            "Gap at connections[5]: partial_request",
            "Gap at connections[6]: missing_direction",
            "Gap at connections[7]: sequence_discontinuity",
        ]
    );
    assert!(text.contains("Pending requests: 1"));
    assert!(text.contains("Response sequence: offset -8"));
    assert!(text.contains("Use --json for all 8 connection gaps"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_completed_help_and_private_option_errors() {
    let sandbox = Sandbox::new("http-client-options");
    let path = sandbox.path("private-report");
    let help = sandbox
        .gewyvern_command()
        .args(["evidence", "http", "--help"])
        .output()
        .unwrap();
    assert!(help.status.success() && help.stderr.is_empty());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--client-completed"));

    let reject = |args: &[&str]| {
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", "http", "--report"])
            .arg(&path)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, "evidence_http_options_invalid", "input", false, 2);
        let error = String::from_utf8_lossy(&out.stderr);
        for secret in [
            "private-report",
            "private-count",
            "synthetic-private",
            "853920001",
            "18446744073709551616",
        ] {
            assert!(!error.contains(secret), "leaked {secret}");
        }
    };
    fs::write(&path, TIMING).unwrap();
    for value in [
        "",
        "+4",
        "-1",
        " 4",
        "4 ",
        "4.0",
        "4_0",
        "\u{ff14}",
        "18446744073709551616",
        "private-count",
    ] {
        reject(&["--client-completed", value, "--json"]);
    }
    reject(&["--json", "--client-completed"]);
    reject(&["--client-completed", "--json"]);
    reject(&[
        "--client-completed",
        "853920001",
        "--json",
        "--client-completed",
        "853920001",
    ]);
    for input in [PREFIX, SEQUENCE] {
        fs::write(&path, input).unwrap();
        reject(&["--json", "--client-completed", "853920001"]);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_counts_only_completed_pairs_and_preserves_capture_evidence() {
    let sandbox = Sandbox::new("http-client");
    let path = sandbox.path("private-report");
    let empty = empty_timing();
    for (input, client, observed, relation, assessment, exit) in [
        (TIMING, 4, 4, "equal", "observed", 0),
        (TIMING, 0, 4, "observed_higher", "gaps", 3),
        (TIMING, u64::MAX, 4, "client_higher", "gaps", 3),
        (ROLLING, 18, 18, "equal", "gaps", 3),
        (empty.as_str(), 0, 0, "equal", "no_observations", 3),
    ] {
        fs::write(&path, input).unwrap();
        let out = sandbox
            .gewyvern_command()
            .args([
                "evidence",
                "http",
                "--client-completed",
                &client.to_string(),
            ])
            .arg("--report")
            .arg(&path)
            .arg("--json")
            .output()
            .unwrap();
        let mut expected = serde_json::to_value(diagnose(input).unwrap()).unwrap();
        expected["assessment"] = json!(assessment);
        evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
    }

    fs::write(&path, TIMING).unwrap();
    let out = sandbox
        .gewyvern_command()
        .args(["evidence", "http", "--report"])
        .arg(&path)
        .args(["--client-completed", "7"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(out.stderr.is_empty());
    let text = String::from_utf8(out.stdout).unwrap();
    let comparison = text
        .lines()
        .find(|line| line.contains("Client comparison:"))
        .unwrap();
    assert!(
        comparison.contains('7') && comparison.contains('4'),
        "{text}"
    );
    assert!(text.contains("not a loss count"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn broken_reports_and_read_errors_are_machine_readable_without_echoing_input() {
    let sandbox = Sandbox::new("http-read");
    let path = sandbox.path("private-filename");
    let check = |code, category, extra: &[&str]| {
        let result = sandbox
            .gewyvern_command()
            .args(["evidence", "http", "--report"])
            .arg(&path)
            .arg("--json")
            .args(extra)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert_machine_error(&result, code, category, false, 2);
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(!error.contains("private-") && !error.contains("853920001"));
        error
    };
    let unreadable = || check("evidence_http_read_failed", "io", &[]);
    let invalid = || check("evidence_http_report_invalid", "input", &[]);
    unreadable();
    fs::write(&path, b"\xff").unwrap();
    unreadable();
    fs::write(&path, r#"{"kind":"private-value"}"#).unwrap();
    invalid();
    check(
        "evidence_http_report_invalid",
        "input",
        &["--client-completed", "853920001"],
    );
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
