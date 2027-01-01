use super::*;
use gewyvern::evidence::http2::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../docs/fixtures/http2-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

fn report(sandbox: &Sandbox, json: bool) -> Output {
    report_with_args(sandbox, if json { &["--json"] } else { &[] })
}

fn report_with_args(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .gewyvern_command()
        .env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "http2", "--report"])
        .arg(sandbox.path("private-report"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn documented_minimal_trace_links_the_out_of_order_response() {
    let sandbox = Sandbox::new("http2-guide");
    let raw = include_str!("../../docs/http2-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    fs::write(sandbox.path("private-report"), raw).unwrap();
    let out = report(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty());
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    let summary = &result["exchange_summary"];
    assert_eq!(summary["peak_open_requests"], 2);
    assert_eq!(summary["requests"][0]["reset_at"], 3);
    assert_eq!(summary["requests"][0]["state"], "reset");
    assert_eq!(summary["requests"][1]["response_end_at"], 2);
    assert_eq!(summary["requests"][1]["state"], "complete");
    assert_eq!(result["observations"][0]["events"][2]["request_index"], 1);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn help_and_option_errors_are_available_before_bootstrap() {
    evidence_cli::assert_report_options("http2");
}

#[test]
fn published_samples_are_read_only_and_match_the_library_including_gaps() {
    let sandbox = Sandbox::new("http2-samples");
    fs::write(sandbox.path("broken"), "[broken private").unwrap();
    let path = sandbox.path("private-report");
    for (raw, code, snippet) in [
        (sample!("server"), 0, "GOAWAY last stream 3"),
        (
            sample!("resets"),
            0,
            "Client RST_STREAM stream 1 code 8 CANCEL",
        ),
        (sample!("push"), 0, "PUSH_PROMISE"),
        (sample!("flow"), 0, "44 body + 2 padding = 46 flow octets"),
        (sample!("ordered"), 0, "peak open on one socket: 2"),
        (
            sample!("connection"),
            0,
            "model Server connection 0, stream 32786",
        ),
        (sample!("unresolved"), 3, "AfterReset"),
        (
            sample!("gaps"),
            3,
            "server sequence_discontinuity, client framed",
        ),
        (
            r#"{"schema_version":1,"kind":"http2_exchange_trace","connections":[]}"#,
            3,
            "no observations",
        ),
    ] {
        fs::write(&path, raw).unwrap();
        for machine in [false, true] {
            let out = report(&sandbox, machine);
            assert_eq!(out.status.code(), Some(code), "{snippet}: {out:?}");
            assert!(out.stderr.is_empty());
            let text = String::from_utf8(out.stdout).unwrap();
            for hidden in [
                "private",
                "82006",
                "45222",
                "socket_cookie",
                "local_port",
                "/sys/fs/",
            ] {
                assert!(!text.contains(hidden), "{hidden}");
            }
            if machine {
                let result: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(result["schema_version"], 1);
                assert_eq!(result["kind"], "http2_evidence");
                assert!(result.get("completion_check").is_none());
                assert_eq!(result, json!(diagnose(raw).unwrap()));
                assert_eq!(
                    result.get("exchange_summary").is_some(),
                    raw.contains("http2_exchange_trace")
                );
            } else {
                assert!(!text.contains("Client comparison:"));
                assert!(text.contains(snippet), "{snippet}: {text}");
            }
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_counts_both_ends_per_connection_and_preserves_existing_gaps() {
    let sandbox = Sandbox::new("http2-client");
    let path = sandbox.path("private-report");
    // The first socket has two completions and a reset. On the second socket
    // only the request end distinguishes an early response from a late reset.
    let trace = |request_ended: bool| {
        let mut doc: Value = serde_json::from_str(sample!("ordered")).unwrap();
        doc["connections"].as_array_mut().unwrap().push(json!({"events":[
            {"from":"client","frame":{"type":"request_headers","stream_id":1,"end_stream":request_ended}},
            {"from":"server","frame":{"type":"response_headers","stream_id":1,"status":503,"end_stream":true}},
            {"from":"server","frame":{"type":"rst_stream","stream_id":1,"error_code":0}}
        ]}));
        doc.to_string()
    };
    let early = trace(false);
    let late = trace(true);
    for (raw, client, observed, relation, exit) in [
        (early.as_str(), 2, 2, "equal", 0),
        (late.as_str(), 3, 3, "equal", 0),
        (late.as_str(), 0, 3, "observed_higher", 3),
        (early.as_str(), u64::MAX, 2, "client_higher", 3),
        (sample!("unresolved"), 1, 1, "equal", 3),
        (sample!("unresolved"), 2, 1, "client_higher", 3),
    ] {
        fs::write(&path, raw).unwrap();
        let out = report_with_args(
            &sandbox,
            &["--client-completed", &client.to_string(), "--json"],
        );
        let mut expected = json!(diagnose(raw).unwrap());
        assert_eq!(expected["exchange_summary"]["complete"], observed);
        if client != observed {
            expected["assessment"] = json!("gaps");
        }
        evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
    }

    fs::write(&path, sample!("ordered")).unwrap();
    for (count, exit) in [("2", 0), ("1", 3)] {
        let out = report_with_args(&sandbox, &["--client-completed", count]);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("peak open on one socket: 2"));
        assert!(text.contains("Client comparison:"));
        if exit == 3 {
            assert!(text.contains("not a loss count"));
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_count_rejects_unordered_sources_and_invalid_options_without_echoing_values() {
    let sandbox = Sandbox::new("http2-client-options");
    let path = sandbox.path("private-report");
    let reject = |args: &[&str]| {
        let out = report_with_args(&sandbox, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, "evidence_http2_options_invalid", "input", false, 2);
        let error = String::from_utf8_lossy(&out.stderr);
        for secret in ["private", "82006", "853920001", "18446744073709551616"] {
            assert!(!error.contains(secret), "leaked {secret}");
        }
    };
    fs::write(&path, sample!("ordered")).unwrap();
    for bad in [
        "",
        "+1",
        "-1",
        "1.5",
        "private-count",
        "18446744073709551616",
    ] {
        reject(&["--client-completed", bad, "--json"]);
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
    for raw in [
        sample!("server"),
        sample!("resets"),
        sample!("push"),
        sample!("flow"),
    ] {
        fs::write(&path, raw).unwrap();
        reject(&["--json", "--client-completed", "853920001"]);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn multiplexed_interleavings_never_steal_a_sibling_or_next_sockets_reply() {
    let sandbox = Sandbox::new("http2-interleavings");
    let mut connections = Vec::new();
    let mut expected = Vec::new();
    // All merges of two per-stream pairs preserving each stream's order.
    for order in [
        [0, 1, 2, 3],
        [0, 2, 1, 3],
        [0, 2, 3, 1],
        [2, 0, 1, 3],
        [2, 0, 3, 1],
        [2, 3, 0, 1],
    ] {
        for reset in [[false, false], [true, false], [false, true], [true, true]] {
            let mut events: Vec<_> = [1,3].into_iter().map(|id|
                json!({"from":"client","frame":{"type":"request_headers","stream_id":id,"end_stream":true}})
            ).collect();
            let mut indexes = vec![0, 1];
            for which in order {
                let n = which / 2;
                let id = 2 * n + 1;
                let frame = if which % 2 == 0 {
                    json!({"type":"response_headers","stream_id":id,"status":if n==0 {200} else {503},"end_stream":false})
                } else if reset[n] {
                    json!({"type":"rst_stream","stream_id":id,"error_code":8})
                } else {
                    json!({"type":"data","stream_id":id,"data_octets":id,"flow_controlled_octets":id,"end_stream":true})
                };
                events.push(json!({"from":"server","frame":frame}));
                indexes.push(n);
            }
            events.push(json!({"from":"server","frame":{"type":"goaway","last_stream_id":3,"error_code":0}}));
            connections.push(json!({"events":events}));
            expected.push((indexes, reset));
        }
    }
    fs::write(
        sandbox.path("private-report"),
        json!({
            "kind":"http2_exchange_trace","schema_version":1,"connections":connections
        })
        .to_string(),
    )
    .unwrap();
    let out = report(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    let summary = &result["exchange_summary"];
    assert_eq!(summary["complete"], 24);
    assert_eq!(summary["reset"], 24);
    assert_eq!(summary["multiplexed_connections"], 24);
    assert_eq!(summary["peak_open_requests"], 2);
    for (i, (indexes, reset)) in expected.into_iter().enumerate() {
        let events = &result["observations"][i]["events"];
        for (j, n) in indexes.into_iter().enumerate() {
            assert_eq!(events[j]["request_index"], 2 * i + n);
        }
        assert!(events[6].get("request_index").is_none());
        for (n, was_reset) in reset.into_iter().enumerate() {
            let r = &summary["requests"][2 * i + n];
            assert_eq!(r["connection_index"], i);
            assert_eq!(r["stream_id"], 2 * n + 1);
            assert_eq!(r["status"], if n == 0 { 200 } else { 503 });
            assert_eq!(r["state"], if was_reset { "reset" } else { "complete" });
            assert_eq!(r["response_end_at"].is_null(), was_reset);
            assert_eq!(r["reset_at"].is_number(), was_reset);
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn settings_gaps_are_not_reported_as_a_missing_direction_or_an_unfinished_request() {
    let sandbox = Sandbox::new("http2-push-coverage");
    let mut raw: Value = serde_json::from_str(sample!("push")).unwrap();
    raw["incomplete"] = json!(true);
    for status in ["unmatched_ack", "invalid_map_record"] {
        raw["connections"][0]["push_settings"] = json!({"status":status});
        fs::write(sandbox.path("private-report"), raw.to_string()).unwrap();
        let out = report(&sandbox, false);
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.contains(&format!("server framed, client framed, push {status}")),
            "{text}"
        );
        assert!(!text.contains("request["));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn counter_only_gaps_cannot_be_assigned_to_a_stream_or_an_rpc() {
    let sandbox = Sandbox::new("http2-counter-only");
    let mut raw: Value = serde_json::from_str(sample!("flow")).unwrap();
    raw["incomplete"] = json!(true);
    raw["counters"]["admission_failures"] = json!(3);
    let path = sandbox.path("private-report");
    fs::write(&path, raw.to_string()).unwrap();
    for reader in ["http2", "grpc"] {
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", reader, "--report"])
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("Capture incomplete: counters only"), "{text}");
        assert!(text.contains("3 admission failures"), "{text}");
        assert!(!text.contains("connections[0] gap:"));
        assert!(!text.contains("request["));
        assert!(!text.contains("Client comparison:"));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn repeated_resets_do_not_hide_the_missing_half_of_later_requests() {
    let sandbox = Sandbox::new("http2-pending-ends");
    let mut events = Vec::new();
    for id in (1..=17).step_by(2) {
        events.push(json!({"from":"client","frame":{
            "type":"request_headers","stream_id":id,"end_stream":id == 15
        }}));
        if id <= 11 {
            events.push(json!({"from":"server","frame":{"type":"rst_stream","stream_id":id,"error_code":8}}));
        } else if id == 13 {
            events.push(json!({"from":"server","frame":{"type":"response_headers","stream_id":id,"status":503,"end_stream":true}}));
        }
    }
    let doc =
        json!({"kind":"http2_exchange_trace","schema_version":1,"connections":[{"events":events}]});
    fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
    let out = report_with_args(&sandbox, &["--client-completed", "0"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.matches("  request[").count(), 5, "{text}");
    for detail in [
        "reset: 6",
        "pending: 3",
        "before response end; not a completion",
        "request[6]",
        "response ended; request end not observed",
        "request[7]",
        "request ended; no final response headers observed",
        "request[8]",
        "neither request nor response end observed",
    ] {
        assert!(text.contains(detail), "{detail}: {text}");
    }
    assert!(!text.contains("Capture incomplete"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn late_issues_remain_visible_when_normal_examples_are_limited() {
    let sandbox = Sandbox::new("http2-late");
    let mut raw: Value = serde_json::from_str(sample!("ordered")).unwrap();
    raw["connections"][0]["events"].as_array_mut().unwrap().push(
        json!({"from":"server","frame":{"type":"response_headers","stream_id":5,"status":200,"end_stream":true}})
    );
    fs::write(sandbox.path("private-report"), raw.to_string()).unwrap();
    let out = report(&sandbox, false);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.lines()
            .any(|s| s.contains("events[17]") && s.contains("AfterReset"))
    );
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn invalid_files_are_atomic_and_do_not_echo_paths_headers_or_payloads() {
    let sandbox = Sandbox::new("http2-input");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let out = report(&sandbox, true);
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, category, false, 2);
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(!text.contains("private") && !text.contains("82006"));
        text
    };
    let io = || check("evidence_http2_read_failed", "io");
    let invalid = || check("evidence_http2_report_invalid", "input");
    io();
    fs::write(&path, b"\xff").unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for raw in [
        sample!("flow").replace(
            "\"data_octets\":9",
            "\"data_octets\":9,\"payload\":\"private\"",
        ),
        sample!("ordered").replace(
            "\"type\":\"goaway\"",
            "\"type\":\"goaway\",\"headers\":\"private\"",
        ),
        sample!("ordered").replace("\"from\":\"server\"", "\"from\":\"private\""),
        sample!("unresolved").replace("\"status\":204", "\"status\":204,\"path\":\"private\""),
    ] {
        fs::write(&path, raw).unwrap();
        invalid();
        let out = report(&sandbox, false);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    }
    fs::write(
        &path,
        sample!("ordered").replace("\"last_stream_id\":5", "\"last_stream_id\":2147483648"),
    )
    .unwrap();
    let err = invalid();
    assert!(err.contains("connections[0]") && err.contains("events[16]"));
    #[cfg(unix)]
    {
        let target = sandbox.path("real");
        fs::write(&target, sample!("ordered")).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}
