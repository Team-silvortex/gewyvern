use super::*;
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../docs/fixtures/nats-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

const COMPLETED: &str = "--client-completed";
const REPLIES: &str = "--client-received-replies";

fn report_command(sandbox: &Sandbox) -> Command {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("invalid-private"))
        .args(["evidence", "nats", "--report"])
        .arg(sandbox.path("private-report"));
    cmd
}

fn invoke(sandbox: &Sandbox, machine: bool) -> Output {
    let mut cmd = report_command(sandbox);
    if machine {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn help_and_invalid_options_do_not_start_a_collector() {
    evidence_cli::assert_report_options("nats");
}

#[test]
fn backend_counts_complete_frames_but_cannot_identify_subscribers() {
    let sandbox = Sandbox::new("nats-saved");
    fs::write(sandbox.path("private-report"), sample!("backend")).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["kind"], "nats_evidence");
    assert_eq!(doc["totals"]["messages"], 4);
    assert_eq!(doc["totals"]["header_messages"], 2);
    assert_eq!(doc["totals"]["payload_bytes"], 50);
    assert_eq!(doc["totals"]["header_bytes"], 84);
    assert_eq!(doc["totals"]["empty_payloads"], 2);
    assert!(doc.get("exchange_summary").is_none());
    let text = String::from_utf8(out.stdout).unwrap();
    for key in [
        "private",
        "socket_cookie",
        "local_port",
        "sid",
        "subject",
        "queue",
        "request_order",
    ] {
        assert!(!text.contains(key), "{key}");
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn ordinary_overlapping_subscriptions_keep_distinct_delivery_links() {
    let sandbox = Sandbox::new("nats-overlap");
    let source = json!({"schema_version":1,"kind":"nats_core_exchange_trace","connections":[
        {"events":[{"order":3,"frame":{"type":"publish","subject":[1,2],"payload_bytes":0}}]},
        {"events":[
            {"order":1,"frame":{"type":"subscribe","sid":1,"filter":[1,"*"]}},
            {"order":2,"frame":{"type":"subscribe","sid":2,"filter":[1,2]}},
            {"order":4,"frame":{"type":"message","sid":2,"subject":[1,2],"payload_bytes":0,"publish_order":3}},
            {"order":5,"frame":{"type":"message","sid":1,"subject":[1,2],"payload_bytes":0,"publish_order":3}}
        ]}
    ]});
    fs::write(sandbox.path("private-report"), source.to_string()).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &doc["exchange_summary"];
    assert_eq!(s["publishes"][0]["delivery_orders"], json!([4, 5]));
    assert_eq!(s["subscriptions"][0]["delivery_orders"], json!([5]));
    assert_eq!(s["subscriptions"][1]["delivery_orders"], json!([4]));
    assert_eq!(s["ordinary_deliveries"], 2);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn all_saved_examples_match_the_library_with_invalid_config_and_no_writes() {
    let sandbox = Sandbox::new("nats-examples");
    fs::write(sandbox.path("invalid-private"), "[invalid").unwrap();
    let path = sandbox.path("private-report");
    for (src, status, expected) in [
        (
            sample!("backend"),
            0,
            [
                "MSG: 2; HMSG: 2",
                "Delivery sizes only",
                "empty payloads: 2",
            ],
        ),
        (
            sample!("fanout"),
            0,
            [
                "linked ordinary: 4; linked queue: 6",
                "order=10: 4 linked deliveries",
                "order=30: 2 linked deliveries",
            ],
        ),
        (
            sample!("requests"),
            0,
            [
                "Requests: 4; answered: 2; no responders: 1; timed out: 1; pending: 0",
                "distinct replies received: 3; late replies: 1",
                "order=10: answered; replies: 2",
            ],
        ),
        (
            sample!("reuse"),
            3,
            [
                "pending: 2",
                "reply subject reused; need a request reference",
                "not the requester connection",
            ],
        ),
        (
            sample!("epochs"),
            3,
            [
                "Queue conflicts: 1; duplicate deliveries: 1",
                "inactive subscription or wrong epoch",
                "another member of the same queue group",
            ],
        ),
    ] {
        fs::write(&path, src).unwrap();
        for machine in [false, true] {
            let out = invoke(&sandbox, machine);
            assert_eq!(out.status.code(), Some(status), "{out:?}");
            assert!(out.stderr.is_empty());
            let text = String::from_utf8(out.stdout).unwrap();
            assert!(!text.contains("private"));
            if machine {
                let doc: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(doc["schema_version"], 1);
                assert_eq!(doc["kind"], "nats_evidence");
                assert!(doc.get("completion_check").is_none());
                assert!(doc.get("reply_receipt_check").is_none());
                assert_eq!(doc, json!(gewyvern::evidence::nats::diagnose(src).unwrap()));
            } else {
                for phrase in expected {
                    assert!(text.contains(phrase), "{phrase}: {text}");
                }
                if src == sample!("fanout") {
                    for route in [
                        "order=11: connections[1] sid=2 epoch=0 ordinary",
                        "order=12: connections[1] sid=3 epoch=0 queue[7]",
                        "order=13: connections[3] sid=1 epoch=0 queue[9]",
                        "order=21: connections[2] sid=1 epoch=0 queue[7]",
                    ] {
                        assert!(text.contains(route), "{route}: {text}");
                    }
                }
                if src == sample!("requests") {
                    assert!(text.contains("first response published=15; first receipt=17"));
                    assert!(text.contains("terminal order=28; first late receipt=30"));
                }
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), src);
            assert_runtime_roots_absent(&sandbox);
        }
    }
}

// Keep the original subscriptions but isolate individual request histories.
fn request_window(first: u64, last: u64) -> String {
    let mut trace: Value = serde_json::from_str(sample!("requests")).unwrap();
    for row in trace["connections"].as_array_mut().unwrap() {
        row["events"].as_array_mut().unwrap().retain(|e| {
            e["frame"]["type"] == "subscribe"
                || (first..=last).contains(&e["order"].as_u64().unwrap())
        });
    }
    trace.to_string()
}

#[test]
fn completed_requests_and_distinct_on_time_replies_are_independent() {
    let sandbox = Sandbox::new("nats-comparisons");
    let path = sandbox.path("private-report");
    let empty = r#"{"schema_version":1,"kind":"nats_core_exchange_trace","connections":[]}"#;
    // Request 10 has replies 20 and 22. Publication 15 reaches a bystander
    // at 16 and two requester subscriptions at 17 and 18, but counts once.
    let multiple = request_window(10, 22);
    let multiple = multiple.as_str();
    let equal = |n: u64| Some((n, n, "equal"));
    for (src, completed, replies, assessment) in [
        (sample!("requests"), equal(3), equal(3), "observed"),
        (request_window(10, 15).as_str(), equal(0), equal(0), "gaps"),
        (request_window(10, 16).as_str(), equal(0), equal(0), "gaps"),
        (multiple, equal(2), None, "observed"),
        (multiple, None, equal(3), "observed"),
        (multiple, Some((3, 2, "client_higher")), equal(3), "gaps"),
        (multiple, equal(2), Some((1, 3, "observed_higher")), "gaps"),
        (
            multiple,
            Some((1, 2, "observed_higher")),
            Some((4, 3, "client_higher")),
            "gaps",
        ),
        // Only the explicit 503 counts as a completion, not the timeout or late reply.
        (
            request_window(25, 26).as_str(),
            equal(1),
            equal(0),
            "observed",
        ),
        (
            request_window(27, 30).as_str(),
            equal(0),
            equal(0),
            "observed",
        ),
        // Only order 10 resolves a request despite inbox reuse and a receipt elsewhere.
        (sample!("reuse"), equal(1), equal(1), "gaps"),
        (sample!("fanout"), equal(0), equal(0), "observed"),
        (empty, equal(0), equal(0), "no_observations"),
        (empty, None, Some((u64::MAX, 0, "client_higher")), "gaps"),
    ] {
        fs::write(&path, src).unwrap();
        let mut cmd = report_command(&sandbox);
        let mut expected = json!(gewyvern::evidence::nats::diagnose(src).unwrap());
        expected["assessment"] = json!(assessment);
        let exit = if assessment == "observed" { 0 } else { 3 };
        if let Some((client, observed, relation)) = replies {
            cmd.arg(REPLIES).arg(client.to_string());
            expected["reply_receipt_check"] = json!({
                "client_received_replies": client,
                "observed_received_replies": observed,
                "relation": relation,
                "absolute_difference": client.abs_diff(observed),
            });
        }
        cmd.arg("--json");
        if let Some((client, observed, relation)) = completed {
            let out = cmd.arg(COMPLETED).arg(client.to_string()).output().unwrap();
            evidence_cli::assert_compared_json(&out, expected, client, observed, relation, exit);
        } else {
            let out = cmd.output().unwrap();
            assert_eq!(out.status.code(), Some(exit), "{out:?}");
            assert!(out.stderr.is_empty());
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stdout).unwrap(),
                expected
            );
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), src);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn human_comparisons_name_only_the_requested_units() {
    let sandbox = Sandbox::new("nats-comparison-text");
    fs::write(sandbox.path("private-report"), request_window(10, 22)).unwrap();
    for (args, exit) in [
        (&[COMPLETED, "2"][..], 0),
        (&[REPLIES, "3"][..], 0),
        (&[COMPLETED, "2", REPLIES, "4"][..], 3),
    ] {
        let out = report_command(&sandbox).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            text.contains("Client comparison:"),
            args.contains(&COMPLETED)
        );
        assert_eq!(text.contains("Reply comparison:"), args.contains(&REPLIES));
        assert!(text.contains("order=10: answered; replies: 2"));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn a_late_published_but_unreceived_reply_is_not_hidden_by_other_pending_requests() {
    let sandbox = Sandbox::new("nats-mixed-pending");
    let requests = (1..=6).map(|order| json!({
        "order":order, "frame":{"type":"publish","subject":[3],"reply_subject":[9,order],"payload_bytes":0}
    })).collect::<Vec<_>>();
    let trace = json!({
        "kind":"nats_core_exchange_trace", "schema_version":1,
        "connections":[{"events":requests},{"events":[
            {"order":7,"frame":{"type":"response","subject":[9,6],"request_order":6,"payload_bytes":0}}
        ]}]
    });
    fs::write(sandbox.path("private-report"), trace.to_string()).unwrap();
    let out = report_command(&sandbox)
        .args([COMPLETED, "0", REPLIES, "0"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("no linked response publication"), "{text}");
    assert!(text.contains("order=6: pending; replies: 0; late: 0; first response published=7; published but no requester receipt observed"), "{text}");
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn delivery_sizes_reject_each_comparison_only_after_full_validation() {
    let sandbox = Sandbox::new("nats-comparison-source");
    let mut invalid: Value = serde_json::from_str(sample!("backend")).unwrap();
    invalid["connections"][0]["events"][3]["payload_bytes"] = json!(1048577);
    for (src, code) in [
        (sample!("backend"), "evidence_nats_options_invalid"),
        (invalid.to_string().as_str(), "evidence_nats_report_invalid"),
    ] {
        fs::write(sandbox.path("private-report"), src).unwrap();
        for args in [
            &[COMPLETED, "0"][..],
            &[REPLIES, "0"],
            &[COMPLETED, "0", REPLIES, "0"],
        ] {
            let out = report_command(&sandbox)
                .args(args)
                .arg("--json")
                .output()
                .unwrap();
            assert!(out.stdout.is_empty());
            assert_machine_error(&out, code, "input", false, 2);
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn greeting_only_is_not_a_message_and_counter_only_gap_is_reported() {
    let sandbox = Sandbox::new("nats-none");
    let path = sandbox.path("private-report");
    let mut doc: Value = serde_json::from_str(sample!("backend")).unwrap();
    doc["connections"][0]["events"] = json!([]);
    for (counter, label) in [(0, "no observations"), (1, "gaps")] {
        doc["counters"]["admission_failures"] = json!(counter);
        doc["incomplete"] = json!(counter != 0);
        fs::write(&path, doc.to_string()).unwrap();
        let out = invoke(&sandbox, false);
        assert_eq!(out.status.code(), Some(3));
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains(label));
        assert_eq!(
            text.contains("Capture incomplete: counters only"),
            counter != 0
        );
        assert_eq!(text.contains("1 admission failure"), counter != 0);
        assert!(out.stderr.is_empty());
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn bad_input_has_no_partial_stdout_private_fields_or_side_effects() {
    let sandbox = Sandbox::new("nats-errors");
    let path = sandbox.path("private-report");
    let check = |error, category| {
        let out = invoke(&sandbox, true);
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, error, category, false, 2);
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(!stderr.contains("private"));
        let out = invoke(&sandbox, false);
        assert!(out.stdout.is_empty());
        assert_eq!(out.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
        stderr
    };
    let invalid = || check("evidence_nats_report_invalid", "input");
    let io = || check("evidence_nats_read_failed", "io");
    io();
    fs::write(&path, [0xff]).unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(gewyvern::evidence::nats::MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for (i, key) in [
        (0, "filter"),
        (1, "queue"),
        (2, "subject"),
        (2, "reply_subject"),
        (3, "payload"),
        (4, "sid"),
        (10, "headers"),
        (13, "body"),
    ] {
        let mut doc: Value = serde_json::from_str(sample!("requests")).unwrap();
        doc["connections"][0]["events"][i]["frame"][key] = json!("private-field");
        fs::write(&path, doc.to_string()).unwrap();
        invalid();
    }
    let mut doc: Value = serde_json::from_str(sample!("backend")).unwrap();
    doc["connections"][0]["events"][3]["payload_bytes"] = json!(1048577);
    fs::write(&path, doc.to_string()).unwrap();
    assert!(invalid().contains("connections[0].events[3]"));
    #[cfg(unix)]
    {
        let real = sandbox.path("real");
        fs::write(&real, sample!("backend")).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(real, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn documented_request_runs_from_the_cli_without_a_broker() {
    let example = include_str!("../../docs/nats-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let sandbox = Sandbox::new("nats-guide");
    fs::write(sandbox.path("private-report"), example).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &doc["exchange_summary"];
    assert_eq!(s["queue_deliveries"], 1);
    assert_eq!(s["ordinary_deliveries"], 1);
    assert_eq!(s["publishes"][0]["delivery_orders"], json!([4]));
    assert_eq!(s["requests"][0]["response_publish_orders"], json!([5]));
    assert_eq!(s["requests"][0]["reply_orders"], json!([6]));
    assert_eq!(doc["observations"][0]["events"][2]["subscription_index"], 0);
    assert_eq!(doc["observations"][1]["events"][1]["subscription_index"], 1);
    assert_runtime_roots_absent(&sandbox);
}
