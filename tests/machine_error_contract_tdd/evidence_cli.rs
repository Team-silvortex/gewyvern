use super::*;

const EXTRA_COUNTS: [(&str, &str); 5] = [
    ("otlp", "--client-rejected-exports"),
    ("kafka", "--client-acknowledged-batches"),
    ("amqp", "--client-settled-deliveries"),
    ("nats", "--client-received-replies"),
    ("smtp", "--client-accepted-messages"),
];

fn help(sandbox: &Sandbox, args: &[&str]) -> String {
    let out = sandbox.gewyvern_command().args(args).output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{args:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn catalog_matches_dispatch_root_help_and_unknown_command_guidance() {
    let sandbox = Sandbox::new("evidence-readers");
    let catalog = help(&sandbox, &["evidence", "--help"]);
    assert_eq!(catalog, help(&sandbox, &["evidence", "-h"]));
    assert!(help(&sandbox, &["--help"]).contains(catalog.trim_end()));

    let names = [
        "dns",
        "http",
        "http2",
        "grpc",
        "otlp",
        "redis",
        "postgres",
        "mysql",
        "memcached",
        "mqtt",
        "kafka",
        "amqp",
        "nats",
        "smtp",
    ];
    let mut sections = Vec::new();
    for name in names {
        let section = help(&sandbox, &["evidence", name, "--help"]);
        assert!(section.starts_with(&format!("gewyvern evidence {name} ")));
        assert_eq!(section, help(&sandbox, &["evidence", name, "-h"]));
        for (flag, enabled) in std::iter::once(("--client-completed", true))
            .chain(EXTRA_COUNTS.map(|(reader, flag)| (flag, name == reader)))
            .chain(
                ["--client-retransmissions", "--client-timeouts"].map(|flag| (flag, name == "dns")),
            )
        {
            assert_eq!(section.contains(flag), enabled, "{name}: {flag}");
            if enabled {
                continue;
            }
            let out = sandbox
                .gewyvern_command()
                .args([
                    "evidence",
                    name,
                    if name == "dns" { "--udp" } else { "--report" },
                    "private",
                    flag,
                    "1",
                    "--json",
                ])
                .output()
                .unwrap();
            assert!(out.stdout.is_empty());
            assert_machine_error(
                &out,
                &format!("evidence_{name}_options_invalid"),
                "input",
                false,
                2,
            );
        }
        sections.push(section);
    }
    assert_eq!(catalog, sections.join("\n"));
    for args in [
        &["evidence", "--json"][..],
        &["evidence", "other", "--json"],
        &["evidence", "--help", "--json"],
    ] {
        let out = sandbox.gewyvern_command().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, "evidence_options_invalid", "input", false, 2);
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(stderr.contains(
            "dns, http, http2, grpc, otlp, redis, postgres, mysql, memcached, mqtt, kafka, amqp, nats or smtp;"
        ));
    }
    assert_runtime_roots_absent(&sandbox);
}

// Only the verdict and the comparison may change. Let each fixture supply
// its own expected population and verdict independently of the library.
#[track_caller]
pub(super) fn assert_compared_json(
    out: &Output,
    mut expected: serde_json::Value,
    client: u64,
    observed: u64,
    relation: &str,
    exit: i32,
) {
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    assert!(out.stderr.is_empty());
    assert!(expected.get("completion_check").is_none());
    expected["completion_check"] = serde_json::json!({
        "client_completed": client,
        "observed_completed": observed,
        "relation": relation,
        "absolute_difference": client.abs_diff(observed),
    });
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap(),
        expected
    );
}

pub(super) fn assert_report_options(name: &str) {
    let sandbox = Sandbox::new(&format!("{name}-options"));
    let usage = help(&sandbox, &["evidence", name, "--help"]);
    assert!(usage.starts_with(&format!("gewyvern evidence {name} --report")));
    for tail in [
        &[][..],
        &["--help"],
        &["--report"],
        &["--report", ""],
        &["--report", "--tcp"],
        &["--report", "--json"],
        &["--report", "--status"],
        &["--report", "private", "--json"],
        &["--report", "private", "--report", "another"],
        &["--report", "private", "--report", "private"],
        &["--report", "private", "extra"],
        &["--tcp", "private"],
        &["--capture-cgroup", "private"],
    ] {
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", name, "--json"])
            .args(tail)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{name}: {tail:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(
            &out,
            &format!("evidence_{name}_options_invalid"),
            "input",
            false,
            2,
        );
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
        let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["error"]["message"], usage.trim_end());
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn data_reader_comparisons_validate_options_before_io_and_input_before_counting() {
    let sandbox = Sandbox::new("data-comparison-options");
    let path = sandbox.path("private-report");
    fs::write(&path, r#"{"kind":"private-invalid-report"}"#).unwrap();
    let completed = [
        "otlp",
        "redis",
        "postgres",
        "mysql",
        "memcached",
        "mqtt",
        "kafka",
        "amqp",
        "nats",
        "smtp",
    ];
    for (reader, flag) in completed
        .into_iter()
        .map(|r| (r, "--client-completed"))
        .chain(EXTRA_COUNTS)
    {
        let run = |tail: &[&str]| {
            let out = sandbox
                .gewyvern_command()
                .args(["evidence", reader, "--json", "--report"])
                .arg(&path)
                .args(tail)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(2), "{reader}: {out:?}");
            assert!(out.stdout.is_empty());
            let error = String::from_utf8_lossy(&out.stderr);
            for hidden in ["private", "18446744073709551616", "927831"] {
                assert!(!error.contains(hidden), "{reader}: {error}");
            }
            out
        };
        let code = format!("evidence_{reader}_options_invalid");
        for bad in [
            "",
            "+1",
            "-1",
            "1.0",
            "1 ",
            "private",
            "18446744073709551616",
        ] {
            assert_machine_error(&run(&[flag, bad]), &code, "input", false, 2);
        }
        assert_machine_error(&run(&[flag]), &code, "input", false, 2);
        assert_machine_error(
            &run(&[flag, "927831", flag, "927831"]),
            &code,
            "input",
            false,
            2,
        );
        if flag != "--client-completed" {
            assert_machine_error(
                &run(&[flag, "0", "--client-completed", "0", flag, "0"]),
                &code,
                "input",
                false,
                2,
            );
            assert_machine_error(
                &run(&["--client-completed", "0", flag, "18446744073709551616"]),
                &code,
                "input",
                false,
                2,
            );
        }
        assert_machine_error(
            &run(&[flag, "927831"]),
            &format!("evidence_{reader}_report_invalid"),
            "input",
            false,
            2,
        );
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn two_equal_zero_counts_cannot_turn_an_empty_trace_into_observations() {
    use serde_json::{Value, json};
    let sandbox = Sandbox::new("empty-comparisons");
    let path = sandbox.path("private-report");
    for (reader, flag) in EXTRA_COUNTS {
        let (kind, check) = match reader {
            "otlp" => ("otlp_exchange_trace", "export_rejection_check"),
            "kafka" => ("kafka_produce_exchange_trace", "batch_ack_check"),
            "amqp" => ("amqp091_exchange_trace", "delivery_settlement_check"),
            "nats" => ("nats_core_exchange_trace", "reply_receipt_check"),
            "smtp" => ("smtp_exchange_trace", "message_acceptance_check"),
            _ => unreachable!(),
        };
        let trace = if reader == "otlp" {
            json!({"schema_version":1,"kind":kind,"requests":[],"responses":[],
                "source":{"kind":"http2_exchange_trace","schema_version":1,"connections":[]}})
        } else {
            json!({"schema_version":1, "kind":kind, "connections":[]})
        };
        fs::write(&path, trace.to_string()).unwrap();
        let out = sandbox
            .gewyvern_command()
            .args([
                "evidence",
                reader,
                flag,
                "0",
                "--json",
                "--client-completed",
                "0",
                "--report",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3), "{reader}: {out:?}");
        assert!(out.stderr.is_empty());
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["assessment"], "no_observations", "{reader}: {doc}");
        assert_eq!(doc["completion_check"]["relation"], "equal");
        assert_eq!(doc[check]["relation"], "equal");
        assert_eq!(doc["gap_connection_indexes"], json!([]));
        assert!(doc.get("incomplete").is_none());
    }
    assert_runtime_roots_absent(&sandbox);
}

fn check_late_response_headers(reader: &str, limit: usize) {
    use serde_json::json;
    let sandbox = Sandbox::new(&format!("{reader}-late-headers"));
    let path = sandbox.path("private");
    let mut events = Vec::new();
    for id in [1, 3, 5, 7, 9, 11] {
        let mut request = json!({"from":"client","frame":{
            "type":"request_headers","stream_id":id,"end_stream":true
        }});
        if reader == "grpc" {
            request["grpc_request"] = json!(true);
        }
        events.push(request);
    }
    events.push(json!({"from":"server","frame":{
        "type":"response_headers","stream_id":11,"status":200,"end_stream":false
    }}));
    let input = json!({"schema_version":1,"kind":format!("{reader}_exchange_trace"),
                       "connections":[{"events":events}]});
    fs::write(&path, input.to_string()).unwrap();
    let out = sandbox
        .gewyvern_command()
        .args(["evidence", reader, "--report"])
        .arg(&path)
        .args(["--client-completed", "0"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for part in [
        "pending: 6",
        "equal counts",
        "no final response headers observed",
        "request[5] connections[0].events[5] stream 11",
        "request ended; response end not observed",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(text.matches("  request[").count(), limit);
    assert!(!text.contains("Capture incomplete"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn http2_pending_preview_keeps_late_response_headers() {
    check_late_response_headers("http2", 5);
}

#[test]
fn grpc_pending_preview_keeps_late_response_headers() {
    check_late_response_headers("grpc", 4);
}

#[test]
fn global_data_capture_counters_are_not_assigned_to_arbitrary_connections() {
    use serde_json::{Value, json};
    let sandbox = Sandbox::new("data-counter-gap");
    let path = sandbox.path("private");
    for (reader, fixture) in [
        (
            "redis",
            include_str!("../../docs/fixtures/redis-evidence-pipeline-synthetic.json"),
        ),
        (
            "postgres",
            include_str!("../../docs/fixtures/postgres-evidence-backend-synthetic.json"),
        ),
        (
            "mysql",
            include_str!("../../docs/fixtures/mysql-evidence-backend-synthetic.json"),
        ),
        (
            "memcached",
            include_str!("../../docs/fixtures/memcached-evidence-backend-synthetic.json"),
        ),
        (
            "mqtt",
            include_str!("../../docs/fixtures/mqtt-evidence-backend-synthetic.json"),
        ),
        (
            "nats",
            include_str!("../../docs/fixtures/nats-evidence-backend-synthetic.json"),
        ),
        (
            "smtp",
            include_str!("../../docs/fixtures/smtp-evidence-backend-synthetic.json"),
        ),
    ] {
        let mut raw: Value = serde_json::from_str(fixture).unwrap();
        raw["incomplete"] = json!(true);
        raw["counters"]["admission_failures"] = json!(3);
        fs::write(&path, raw.to_string()).unwrap();
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", reader, "--report"])
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3), "{reader}: {out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.contains("Capture incomplete: counters only"),
            "{reader}: {text}"
        );
        assert!(text.contains("3 admission failures"), "{reader}: {text}");
        assert!(!text.contains("(gap)") && !text.contains("Client comparison:"));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn repeated_partial_frames_do_not_hide_a_late_capture_limit_or_blame_a_framed_row() {
    use serde_json::{Value, json};
    let sandbox = Sandbox::new("capture-gap-variety");
    let path = sandbox.path("private-report");
    for (reader, fixture, partial, limit, healthy) in [
        (
            "memcached",
            include_str!("../../docs/fixtures/memcached-evidence-gaps-synthetic.json"),
            0,
            62,
            63,
        ),
        (
            "mqtt",
            include_str!("../../docs/fixtures/mqtt-evidence-gaps-synthetic.json"),
            1,
            63,
            61,
        ),
    ] {
        let mut raw: Value = serde_json::from_str(fixture).unwrap();
        let rows = raw["connections"].as_array_mut().unwrap();
        let fault = rows[partial].clone();
        rows.splice(
            0..0,
            (0..61).map(|i| {
                let mut row = fault.clone();
                row["socket_cookie"] = json!((1000 + i).to_string());
                row["local_port"] = json!(50000 + i);
                row
            }),
        );
        fs::write(&path, raw.to_string()).unwrap();
        let run = |args: &[&str]| {
            let out = sandbox
                .gewyvern_command()
                .args(["evidence", reader, "--report"])
                .arg(&path)
                .args(args)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(3), "{reader}: {out:?}");
            assert!(out.stderr.is_empty());
            String::from_utf8(out.stdout).unwrap()
        };
        let text = run(&[]);
        assert!(
            text.contains("Capture incomplete: affected connections"),
            "{text}"
        );
        assert!(
            text.contains(&format!("connections[{limit}]: limit_reached (gap)")),
            "{text}"
        );
        assert_eq!(text.matches("partial_frame (gap)").count(), 3, "{text}");
        let report: Value = serde_json::from_str(&run(&["--json"])).unwrap();
        let gaps = (0..64).filter(|&i| i != healthy).collect::<Vec<_>>();
        assert_eq!(report["gap_connection_indexes"], json!(gaps));
        assert_eq!(report["incomplete"], true);
        assert!(report.get("completion_check").is_none());
        assert!(report.get("exchange_summary").is_none());
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn malformed_events_keep_the_original_connection_and_event_indexes() {
    use serde_json::{Value, json};

    let sandbox = Sandbox::new("evidence-event-origin");
    let report = sandbox.path("private-report");
    for (name, sample, field, bad) in [
        ("amqp", "channels", "/channel", json!(0)),
        ("kafka", "produce", "/acks", json!(4)),
        ("nats", "fanout", "/order", json!(0)),
        ("nats", "backend", "/header_bytes", json!(0)),
        ("smtp", "backend", "/smtp_code", json!(354)),
        ("memcached", "backend", "/result", json!("private-value")),
        ("mqtt", "duplex", "/frame/qos", json!(3)),
        ("http2", "connection", "/frame/stream_id", json!(0)),
        ("grpc", "partial", "/frame/data_octets", json!(0)),
    ] {
        let fixture = format!(
            "{}/docs/fixtures/{name}-evidence-{sample}-synthetic.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let mut doc: Value = serde_json::from_slice(&fs::read(fixture).unwrap()).unwrap();
        let first = doc["connections"][0].clone();
        let mut second = first.clone();
        if second.get("socket_cookie").is_some() {
            second["socket_cookie"] = json!("999001");
        }
        *second["events"][1].pointer_mut(field).unwrap() = bad;
        doc["connections"] = json!([first, second]);
        fs::write(&report, doc.to_string()).unwrap();
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", name, "--json", "--report"])
            .arg(&report)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{name}/{sample}: {out:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(
            &out,
            &format!("evidence_{name}_report_invalid"),
            "input",
            false,
            2,
        );
        let error: Value = serde_json::from_slice(&out.stderr).unwrap();
        let message = error["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("connections[1]") && message.contains("events[1]"),
            "{name}/{sample}: {message}"
        );
        assert!(!message.contains("private"));
    }
    assert_runtime_roots_absent(&sandbox);
}
