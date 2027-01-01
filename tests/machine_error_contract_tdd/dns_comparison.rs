use super::*;
use serde_json::{Value, json};

const UDP: &str = include_str!("../../docs/fixtures/dns-evidence-udp-synthetic.json");
const REPEATS: &str = include_str!("../../docs/fixtures/dns-evidence-repeats-synthetic.json");
const TCP: &str = include_str!("../../docs/fixtures/dns-evidence-tcp-synthetic.json");
const RESTART: &str =
    include_str!("../../docs/fixtures/dns-evidence-status-restart-synthetic.json");
const UDP_ONLY: &[&str] = &["--udp", "private-udp"];
const COMPLETED: &str = "--client-completed";
const RETRANSMISSIONS: &str = "--client-retransmissions";
const TIMEOUTS: &str = "--client-timeouts";

fn run(sandbox: &Sandbox, sources: &[&str], flags: &[&str]) -> Output {
    let out = sandbox
        .gewyvern_command()
        .current_dir(&sandbox.root)
        .args(["evidence", "dns"])
        .args(sources)
        .args(flags)
        .output()
        .unwrap();
    for bytes in [&out.stdout, &out.stderr] {
        let text = String::from_utf8_lossy(bytes);
        for hidden in [
            "private-",
            "large.fallback.test",
            "payload_bytes",
            "1234567891",
            "987654321",
        ] {
            assert!(!text.contains(hidden), "leaked {hidden}");
        }
    }
    out
}

fn baseline(sandbox: &Sandbox, sources: &[&str], exit: i32) -> Value {
    let out = run(sandbox, sources, &["--json"]);
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    assert!(out.stderr.is_empty());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(report.get("completion_check").is_none());
    assert!(report.get("client_context").is_none());
    assert_eq!(report["tcp_retry"], "not_established");
    report
}

#[test]
fn completions_count_truncated_udp_pairs_but_never_tcp_candidates() {
    let sandbox = Sandbox::new("dns-completed");
    fs::write(sandbox.path("private-udp"), UDP).unwrap();
    fs::write(sandbox.path("private-tcp"), TCP).unwrap();
    let sources = &["--udp", "private-udp", "--tcp", "private-tcp"];
    let base = baseline(&sandbox, sources, 0);
    assert_eq!(base["assessment"], "observed");
    assert_eq!(base["udp"]["matched_pairs"], 1);
    assert_eq!(base["udp"]["messages"]["truncated_responses"], 1);
    assert_eq!(base["tcp"]["candidate_pairs"], 2);
    for (client, relation, exit) in [
        (1, "equal", 0),
        (0, "observed_higher", 3),
        (3, "client_higher", 3),
        (u64::MAX, "client_higher", 3),
    ] {
        let out = run(
            &sandbox,
            sources,
            &[COMPLETED, &client.to_string(), "--json"],
        );
        let mut expected = base.clone();
        if client != 1 {
            expected["assessment"] = json!("gaps");
        }
        evidence_cli::assert_compared_json(&out, expected, client, 1, relation, exit);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn a_failed_udp_response_is_still_a_completion_with_client_context() {
    let sandbox = Sandbox::new("dns-comparison-rcode");
    let mut input: Value = serde_json::from_str(UDP).unwrap();
    // Replace the truncated response with a non-truncated NXDOMAIN.
    let response = &mut input["facts"][1]["kind"];
    response["payload_prefix4"] = json!(0x7411_8183);
    response["payload_bytes"][2]["value"] = json!(0x81);
    response["payload_bytes"][3]["value"] = json!(0x83);
    fs::write(sandbox.path("private-udp"), input.to_string()).unwrap();
    let mut expected = baseline(&sandbox, UDP_ONLY, 0);
    assert_eq!(expected["udp"]["messages"]["header_rcode_counts"]["3"], 1);
    assert_eq!(expected["udp"]["matched_pairs"], 1);
    expected["client_context"] = json!({"client_retransmissions": 7, "client_timeouts": 2});
    let flags = [
        TIMEOUTS,
        "2",
        "--json",
        COMPLETED,
        "1",
        RETRANSMISSIONS,
        "7",
    ];
    let out = run(&sandbox, UDP_ONLY, &flags);
    evidence_cli::assert_compared_json(&out, expected, 1, 1, "equal", 0);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn repeated_ids_and_one_sided_packets_are_not_retry_timeout_or_loss_counts() {
    let sandbox = Sandbox::new("dns-repeats");
    let mut doc: Value = serde_json::from_str(REPEATS).unwrap();
    for incomplete in [true, false] {
        if !incomplete {
            doc["capture"]["incomplete"] = json!(false);
            doc["capture"]["kernel"]["matched"] = json!("8");
            doc["capture"]["kernel"]["ring_dropped"] = json!("0");
        }
        fs::write(sandbox.path("private-udp"), doc.to_string()).unwrap();
        let mut expected = baseline(&sandbox, UDP_ONLY, 3);
        let udp = &expected["udp"];
        assert_eq!(udp["incomplete"], incomplete);
        assert_eq!(
            udp["gaps"],
            json!({
                "ambiguous_id":1, "query_only":1, "response_only":1, "question_mismatch":0
            })
        );
        assert_eq!(
            udp["gap_examples"][0],
            json!({
                "reason":"ambiguous_id", "message_id":10, "query":"1", "response":"2",
                "repeated_query":"3", "repeated_response":"4"
            })
        );
        assert_eq!(udp["matched_pairs"], 1);
        assert_eq!(udp["examples"][0]["message_id"], 40);
        assert_eq!(udp["examples"][0]["header_rcode"], 3);
        // Deliberately disagree with the number of ambiguous and one-sided groups.
        expected["client_context"] = json!({"client_retransmissions":3,"client_timeouts":0});
        let flags = [COMPLETED, "1", RETRANSMISSIONS, "3", TIMEOUTS, "0"];
        let out = run(&sandbox, UDP_ONLY, &[&flags[..], &["--json"]].concat());
        evidence_cli::assert_compared_json(&out, expected, 1, 1, "equal", 3);
        let plain = run(&sandbox, UDP_ONLY, &flags);
        assert_eq!(plain.status.code(), Some(3));
        let text = String::from_utf8(plain.stdout).unwrap();
        for snippet in [
            "repeat query 3, repeat response 4",
            "query without reply, message 20",
            "reply without query, message 30",
            "retransmissions 3; timeouts 0. Context only",
            "A missing reply is not a timeout",
        ] {
            assert!(text.contains(snippet), "{text}");
        }
        assert_eq!(
            text.contains("UDP capture incomplete:"),
            incomplete,
            "{text}"
        );
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn equal_completions_cannot_clear_status_or_capture_gaps() {
    let sandbox = Sandbox::new("dns-comparison-gaps");
    fs::write(sandbox.path("private-udp"), UDP).unwrap();
    fs::write(sandbox.path("private-status"), RESTART).unwrap();
    fs::write(sandbox.path("private-tcp"), TCP).unwrap();
    let check = |sources: &[&str], expected: Value| {
        assert_eq!(expected["assessment"], "gaps");
        let out = run(&sandbox, sources, &["--json", COMPLETED, "1"]);
        evidence_cli::assert_compared_json(&out, expected, 1, 1, "equal", 3);
    };
    let sources = &[
        "--udp",
        "private-udp",
        "--tcp",
        "private-tcp",
        "--status",
        "private-status",
    ];
    let mismatch = baseline(&sandbox, sources, 3);
    assert_eq!(mismatch["status_check"]["same_metadata"], false);
    assert_eq!(mismatch["status_check"]["status"]["run_id"], "synthetic-2");
    assert_eq!(mismatch["udp"]["run_id"], "synthetic-1");
    check(sources, mismatch);

    let mut input: Value = serde_json::from_str(UDP).unwrap();
    input["capture"]["incomplete"] = json!(true);
    input["capture"]["kernel"]["unsupported"] = json!("1");
    fs::write(sandbox.path("private-udp"), input.to_string()).unwrap();
    let partial = baseline(&sandbox, UDP_ONLY, 3);
    assert_eq!(partial["udp"]["incomplete"], true);
    check(UDP_ONLY, partial);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn partial_tcp_direction_and_counter_only_gap_never_change_a_udp_completion() {
    let sandbox = Sandbox::new("dns-incomplete");
    fs::write(sandbox.path("private-udp"), UDP).unwrap();
    for partial in [false, true] {
        let mut tcp: Value = serde_json::from_str(TCP).unwrap();
        tcp["incomplete"] = json!(true);
        if partial {
            let mut row = tcp["connections"][0].clone();
            row["socket_cookie"] = json!("541");
            row["local_port"] = json!(50003);
            row["responses"] = json!({"outcome":"partial_frame","frames":[]});
            tcp["connections"].as_array_mut().unwrap().push(row);
        } else {
            tcp["counters"]["missing_cookie"] = json!(3);
        }
        fs::write(sandbox.path("private-tcp"), tcp.to_string()).unwrap();
        let args = [
            "--udp",
            "private-udp",
            "--tcp",
            "private-tcp",
            COMPLETED,
            "1",
        ];
        let out = run(&sandbox, &args, &["--json"]);
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["completion_check"]["relation"], "equal");
        assert_eq!(doc["udp"]["incomplete"], false);
        assert_eq!(doc["tcp"]["incomplete"], true);
        assert_eq!(doc["tcp"]["candidate_pairs"], 2);
        let plain = run(&sandbox, &args, &[]);
        assert_eq!(plain.status.code(), Some(3));
        let text = String::from_utf8(plain.stdout).unwrap();
        if partial {
            assert_eq!(
                doc["tcp"]["direction_gaps"],
                json!([{
                    "connection_index":1,"queries":"framed","responses":"partial_frame"
                }])
            );
            assert!(
                text.contains("connections[1]: queries=framed, responses=partial_frame"),
                "{text}"
            );
        } else {
            assert!(doc["tcp"].get("direction_gaps").is_none());
            assert!(text.contains("Capture incomplete: counters only"), "{text}");
        }
        assert!(!text.contains("connections[0]:"));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_context_is_optional_independent_and_never_an_observation() {
    let sandbox = Sandbox::new("dns-client-context");
    fs::write(sandbox.path("private-udp"), UDP).unwrap();
    let base = baseline(&sandbox, UDP_ONLY, 0);
    assert_eq!(base["assessment"], "observed");
    for (flags, context) in [
        (
            &["--json", RETRANSMISSIONS, "7"][..],
            json!({"client_retransmissions": 7}),
        ),
        (&["--json", TIMEOUTS, "2"], json!({"client_timeouts": 2})),
        (
            &[
                "--json",
                TIMEOUTS,
                "0",
                RETRANSMISSIONS,
                "18446744073709551615",
            ],
            json!({"client_retransmissions": u64::MAX, "client_timeouts": 0}),
        ),
    ] {
        let out = run(&sandbox, UDP_ONLY, flags);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert!(out.stderr.is_empty());
        let mut expected = base.clone();
        expected["client_context"] = context;
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report, expected);
    }
    for (flags, comparison, context, exit) in [
        (&[TIMEOUTS, "2"][..], false, true, 0),
        (&[COMPLETED, "1"], true, false, 0),
        (&[COMPLETED, "3", RETRANSMISSIONS, "7"], true, true, 3),
    ] {
        let out = run(&sandbox, UDP_ONLY, flags);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(text.contains("Client comparison:"), comparison, "{text}");
        assert_eq!(text.contains("Client-reported UDP"), context, "{text}");
        assert_eq!(
            text.starts_with("DNS evidence: gaps; UDP completion counts differ"),
            exit == 3,
            "{text}"
        );
        assert!(!text.contains("capture incomplete"), "{text}");
        assert!(text.contains("do not prove"), "{text}");
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn invalid_client_counts_require_udp_and_fail_before_file_access_without_echo() {
    let sandbox = Sandbox::new("dns-count-options");
    // Neither input exists: any attempted read would report a different error.
    let invalid = |source: &str, flags: &[&str]| {
        let out = run(&sandbox, &["--json", source, "private-missing"], flags);
        assert_eq!(out.status.code(), Some(2), "{source} {flags:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, "evidence_dns_options_invalid", "input", false, 2);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!error.contains("927831"));
        assert!(!error.contains("18446744073709551616"));
    };
    for flag in [COMPLETED, RETRANSMISSIONS, TIMEOUTS] {
        invalid("--tcp", &[flag, "927831"]);
        invalid("--udp", &[flag]);
        invalid("--udp", &[flag, "927831", flag, "927831"]);
        for bad in [
            "",
            "+1",
            "-1",
            "1.0",
            "1 ",
            "0x10",
            "private-count",
            "18446744073709551616",
        ] {
            invalid("--udp", &[flag, bad]);
        }
    }
    assert_runtime_roots_absent(&sandbox);
}
