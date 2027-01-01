use super::*;
use gewyvern::evidence::kafka::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../docs/fixtures/kafka-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

fn run(sandbox: &Sandbox, json: bool) -> Output {
    run_with_args(sandbox, if json { &["--json"] } else { &[] })
}

fn run_with_args(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .gewyvern_command()
        .env("GEWY_CONFIG_FILE", sandbox.path("broken-private"))
        .args(["evidence", "kafka", "--report"])
        .arg(sandbox.path("private-report"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn help_and_bad_options_do_not_start_the_runtime() {
    evidence_cli::assert_report_options("kafka");
}

#[test]
fn guide_example_pairs_reversed_partitions_and_counts_only_the_confirmed_batch_once() {
    let doc = include_str!("../../docs/kafka-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let sandbox = Sandbox::new("kafka-guide");
    fs::write(sandbox.path("private-report"), doc).unwrap();
    let out = run(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &report["exchange_summary"];
    assert_eq!(report["totals"]["record_attempts"], 9);
    assert_eq!(s["partial_success"], 1);
    assert_eq!(s["acknowledged"], 1);
    assert_eq!(s["retries"], 1);
    assert_eq!(s["acknowledged_records"], 7);
    assert_eq!(
        s["batches"][1]["first_acknowledged_attempt"],
        json!({"request_index":1,"partition_index":0})
    );
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn both_outputs_are_read_only_and_agree_with_the_reader() {
    let sandbox = Sandbox::new("kafka");
    fs::write(sandbox.path("broken-private"), "[broken").unwrap();
    let file = sandbox.path("private-report");
    for (raw, code, phrases) in [
        (
            sample!("produce"),
            0,
            [
                "acknowledged: 1; partial success: 1; all errors: 1",
                "records in acknowledged batches: 19",
                "acks=0 (none): no reply expected, delivery unconfirmed",
                "error 20 (NOT_ENOUGH_REPLICAS_AFTER_APPEND)",
            ],
        ),
        (
            sample!("retry"),
            0,
            [
                "records in acknowledged batches: 4",
                "batches with multiple acks: 1",
                "Response: events[3] after client timeout",
                "error 46 (DUPLICATE_SEQUENCE_NUMBER)",
            ],
        ),
        (
            sample!("collision"),
            3,
            [
                "ambiguous: 2",
                "ambiguous correlation ID",
                "repeated response",
                "unlinked events: 4",
            ],
        ),
        (
            sample!("gaps"),
            3,
            [
                "unlinked retries: 1",
                "response order gap",
                "incomplete partition match",
                "client timeout without reply",
            ],
        ),
    ] {
        fs::write(&file, raw).unwrap();
        for machine in [true, false] {
            let out = run(&sandbox, machine);
            assert_eq!(out.status.code(), Some(code), "{out:?}");
            assert!(out.stderr.is_empty());
            let text = String::from_utf8(out.stdout).unwrap();
            assert!(!text.contains("private"));
            if machine {
                let doc: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(doc["kind"], "kafka_evidence");
                assert!(doc.get("completion_check").is_none());
                assert_eq!(doc, json!(diagnose(raw).unwrap()));
                if raw == sample!("produce") {
                    let s = &doc["exchange_summary"];
                    assert_eq!(
                        s["requests"][0]["partitions"][0]["response_partition_index"],
                        2
                    );
                    assert_eq!(s["batches"][1]["attempts"][1]["request_index"], 3);
                    assert_eq!(s["acknowledged_on_retry"], 2);
                    assert_eq!(s["errors_by_code"]["87"], 1);
                }
            } else {
                assert!(!text.contains("Client comparison:"));
                for phrase in phrases {
                    assert!(text.contains(phrase), "{phrase}: {text}");
                }
                if raw == sample!("produce") {
                    assert!(text.contains("leader only: 2; all ISR: 3"));
                    assert!(
                        text.contains("batch[1] topic[0] partition 1: request[0] to request[3]")
                    );
                    assert!(text.contains("an append with insufficient replicas"));
                }
            }
            assert_eq!(fs::read_to_string(&file).unwrap(), raw);
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_counts_fully_matched_produce_attempts_not_batches_or_records() {
    let sandbox = Sandbox::new("kafka-client");
    let path = sandbox.path("private-report");
    let [timeout, twice] = [2, 5].map(|end| {
        let mut trace: Value = serde_json::from_str(sample!("retry")).unwrap();
        let events = &mut trace["connections"][0]["events"];
        events.as_array_mut().unwrap().truncate(end);
        trace.to_string()
    });

    for (raw, client, observed, relation, assessment, exit) in [
        // One partial, one all-errors and one acknowledged request; ID 41 needs no reply.
        (sample!("produce"), 3_u64, 3, "equal", "observed", 0),
        (sample!("produce"), 4, 3, "client_higher", "gaps", 3),
        // A timeout alone, then the late ack and its retry ack, then two broker errors.
        (timeout.as_str(), 0, 0, "equal", "gaps", 3),
        (twice.as_str(), 2, 2, "equal", "observed", 0),
        (sample!("retry"), 2, 4, "observed_higher", "gaps", 3),
        // Only ID 32 on each connection is complete; ID 31 has mismatched keys or is pending.
        (sample!("gaps"), 2, 2, "equal", "gaps", 3),
        // Only the first reply to 23 and the independent connection's 22 count.
        (sample!("collision"), 2, 2, "equal", "gaps", 3),
    ] {
        fs::write(&path, raw).unwrap();
        let out = run_with_args(
            &sandbox,
            &["--client-completed", &client.to_string(), "--json"],
        );
        let mut expected = json!(diagnose(raw).unwrap());
        expected["assessment"] = json!(assessment);
        evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
        if raw == twice {
            let report: Value = serde_json::from_slice(&out.stdout).unwrap();
            let s = &report["exchange_summary"];
            assert_eq!(s["acknowledged"], 2);
            assert_eq!(s["late_responses"], 1);
            assert_eq!(s["batches"].as_array().unwrap().len(), 1);
            assert_eq!(s["batches"][0]["acknowledgements"], 2);
            assert_eq!(s["acknowledged_batches"], 1);
            assert_eq!(s["acknowledged_records"], 4);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_keeps_retry_details_without_claiming_loss() {
    let sandbox = Sandbox::new("kafka-client-text");
    fs::write(sandbox.path("private-report"), sample!("retry")).unwrap();
    for (count, exit) in [("4", 0), ("1", 3), ("5", 3)] {
        let out = run_with_args(&sandbox, &["--client-completed", count]);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("Client comparison:"), "{text}");
        assert!(text.contains("batches with multiple acks: 1"), "{text}");
        assert!(
            text.contains("records in acknowledged batches: 4"),
            "{text}"
        );
        if exit == 3 {
            assert!(text.contains("not a loss count"), "{text}");
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn client_comparison_rejects_non_produce_traces_as_invalid_reports() {
    let sandbox = Sandbox::new("kafka-client-source");
    let raw = sample!("produce").replace("kafka_produce_exchange_trace", "private-kind");
    fs::write(sandbox.path("private-report"), raw).unwrap();
    let out = run_with_args(&sandbox, &["--json", "--client-completed", "3"]);
    assert!(out.stdout.is_empty());
    assert_machine_error(&out, "evidence_kafka_report_invalid", "input", false, 2);
    assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn original_and_retry_ack_policy_matrix_keeps_one_batch_per_pair() {
    let sandbox = Sandbox::new("kafka-pairs");
    let mut rows = Vec::new();
    let mut confirmed = 0;
    let mut expected = Vec::new();
    let cases = [
        (0, None),
        (1, Some(0)),
        (-1, Some(0)),
        (-1, Some(7)),
        (-1, Some(20)),
        (-1, Some(46)),
    ];
    for first in cases {
        for second in cases {
            let i = rows.len();
            let mut events = Vec::new();
            let mut acks = 0;
            for (n, (policy, code)) in [first, second].into_iter().enumerate() {
                let mut batch = json!({"topic_index":1,"partition":7,"record_count":i+1});
                if n == 1 {
                    batch["retry_of"] = json!({"connection_index":i,"event_index":0});
                }
                events.push(
                    json!({"type":"produce_request","correlation_id":44,"acks":policy,
                    "partitions":[batch]}),
                );
                if let Some(code) = code {
                    events.push(json!({"type":"produce_response","correlation_id":44,
                        "partitions":[{"topic_index":1,"partition":7,"error_code":code}]}));
                    acks += usize::from(code == 0);
                }
            }
            rows.push(json!({"events":events}));
            if acks > 0 {
                confirmed += i + 1;
            }
            expected.push(acks);
        }
    }
    let input =
        json!({"kind":"kafka_produce_exchange_trace","schema_version":1,"connections":rows});
    fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
    let out = run(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &report["exchange_summary"];
    assert_eq!(s["retries"], 36);
    assert_eq!(s["no_ack_required"], 12);
    assert_eq!(s["all_errors"], 36);
    assert_eq!(s["leader_acknowledgements"], 12);
    assert_eq!(s["all_isr_acknowledgements"], 12);
    assert_eq!(s["acknowledged_batches"], 20);
    assert_eq!(s["multiple_acknowledgements"], 4);
    assert_eq!(s["acknowledged_on_retry"], 8);
    assert_eq!(s["acknowledged_records"], confirmed);
    assert_eq!(s["batches"].as_array().unwrap().len(), 36);
    for (i, count) in expected.into_iter().enumerate() {
        let b = &s["batches"][i];
        assert_eq!(b["acknowledgements"], count);
        assert_eq!(b["attempts"][0]["request_index"], 2 * i);
        assert_eq!(b["attempts"][1]["request_index"], 2 * i + 1);
    }
    // 72 attempts minus the 12 with acks=0. Errors close attempts but
    // do not acknowledge a batch; four pairs both acknowledged the same batch.
    let checked = run_with_args(
        &sandbox,
        &[
            "--client-completed",
            "60",
            "--client-acknowledged-batches",
            "20",
            "--json",
        ],
    );
    assert!(
        checked.status.success() && checked.stderr.is_empty(),
        "{checked:?}"
    );
    let checked: Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(checked["exchange_summary"], *s);
    assert_eq!(checked["completion_check"]["observed_completed"], 60);
    assert_eq!(
        checked["batch_ack_check"]["observed_acknowledged_batches"],
        20
    );
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn private_or_malformed_sources_fail_without_echoing_paths_or_values() {
    let sandbox = Sandbox::new("kafka-invalid");
    let file = sandbox.path("private-report");
    let check = |code, category| {
        let out = run(&sandbox, true);
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, category, false, 2);
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(!text.contains("private"));
        text
    };
    let io = || check("evidence_kafka_read_failed", "io");
    let invalid = || check("evidence_kafka_report_invalid", "input");
    io();
    fs::write(&file, [0xff]).unwrap();
    io();
    fs::File::create(&file)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for (at, key) in [
        ("", "payload"),
        ("/connections/0", "broker"),
        ("/connections/0/events/0", "client_id"),
        ("/connections/0/events/0/partitions/0", "topic"),
        ("/connections/0/events/0/partitions/0", "records"),
        ("/connections/0/events/3/partitions/0", "error_message"),
        ("/connections/1/events/0/partitions/0/retry_of", "key"),
    ] {
        let mut doc: Value = serde_json::from_str(sample!("produce")).unwrap();
        doc.pointer_mut(at).unwrap()[key] = json!("private content");
        fs::write(&file, doc.to_string()).unwrap();
        invalid();
        let out = run(&sandbox, false);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    }
    let mut doc: Value = serde_json::from_str(sample!("produce")).unwrap();
    doc["connections"][1]["events"][0]["acks"] = json!(2);
    fs::write(&file, doc.to_string()).unwrap();
    assert!(invalid().contains("connections[1].events[0]"));
    #[cfg(unix)]
    {
        let target = sandbox.path("real");
        fs::write(&target, sample!("produce")).unwrap();
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(target, &file).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn zero_ack_and_orphan_only_are_different_even_without_any_linked_response() {
    let sandbox = Sandbox::new("kafka-unconfirmed");
    let sample: Value = serde_json::from_str(sample!("produce")).unwrap();
    let events = &sample["connections"][0]["events"];
    for (list, exit, assessment) in [
        (json!([events[1]]), 0, "observed"),
        (json!([events[0]]), 3, "gaps"),
        (json!([events[3]]), 3, "gaps"),
        (json!([]), 3, "no_observations"),
    ] {
        let doc = json!({"kind":"kafka_produce_exchange_trace","schema_version":1,"connections":[{"events":list}]});
        fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
        let out = run(&sandbox, true);
        assert_eq!(out.status.code(), Some(exit));
        assert!(out.stderr.is_empty());
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["assessment"], assessment);
        let s = &report["exchange_summary"];
        assert_eq!(s["acknowledged_records"], 0);
        assert_eq!(s["partition_errors"], 0);
        assert_eq!(s["no_ack_required"], usize::from(exit == 0));

        let checked = run_with_args(
            &sandbox,
            &[
                "--client-completed",
                "0",
                "--client-acknowledged-batches",
                "0",
                "--json",
            ],
        );
        assert_eq!(checked.status.code(), Some(exit));
        assert!(checked.stderr.is_empty());
        let checked: Value = serde_json::from_slice(&checked.stdout).unwrap();
        assert_eq!(checked["assessment"], assessment);
        assert_eq!(checked["exchange_summary"], *s);
        assert_eq!(checked["completion_check"]["relation"], "equal");
        assert_eq!(checked["batch_ack_check"]["relation"], "equal");
    }
    assert_runtime_roots_absent(&sandbox);
}
