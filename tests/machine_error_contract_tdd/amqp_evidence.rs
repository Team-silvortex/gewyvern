use super::*;
use gewyvern::evidence::amqp::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../docs/fixtures/amqp-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

fn invoke(sandbox: &Sandbox, machine: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("invalid-private"))
        .args(["evidence", "amqp", "--report"])
        .arg(sandbox.path("private-report"));
    if machine {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn help_and_bad_options_do_not_start_the_runtime() {
    evidence_cli::assert_report_options("amqp");
}

#[test]
fn guide_example_distinguishes_the_two_ack_domains() {
    let example = include_str!("../../docs/amqp-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let sandbox = Sandbox::new("amqp-guide");
    fs::write(sandbox.path("private-report"), example).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &doc["exchange_summary"];
    assert_eq!(s["confirmed"], 1);
    assert_eq!(s["rejected"], 1);
    assert_eq!(s["delivery_acked"], 1);
    assert_eq!(s["requeue_requested"], 1);
    assert_eq!(s["linked_redeliveries"], 1);
    assert_eq!(s["requests"][1]["response_event_index"], 4);
    assert_eq!(s["requests"][2]["response_event_index"], 3);
    assert_eq!(s["requests"][3]["redelivery_of_request_index"], 2);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn cli_outputs_match_the_reader_do_not_require_config_and_leave_files_alone() {
    let sandbox = Sandbox::new("amqp-example");
    fs::write(sandbox.path("invalid-private"), "[invalid").unwrap();
    let file = sandbox.path("private-report");
    for (source, code, expected) in [
        (
            sample!("channels"),
            0,
            [
                "broker ack: 4; broker nack: 2; confirm not requested: 1",
                "returned and confirmed: 1",
                "client ack: 3",
                "publish seq=1: broker ack at events[15]; returned at events[14]",
            ],
        ),
        (
            sample!("redelivery"),
            0,
            [
                "client ack: 3; client nack: 3; reject: 2; auto-ack: 1",
                "Requeue requested: 3; without requeue: 2; redelivered flags: 4; linked redeliveries: 3",
                "redelivery of request[3]",
                "redelivered flag only",
            ],
        ),
        (
            sample!("epochs"),
            3,
            [
                "closed unresolved: 2",
                "event for a retired channel",
                "close at events[3]",
                "epoch=1 publish seq=1: broker ack at events[10]",
            ],
        ),
        (
            sample!("gaps"),
            3,
            [
                "missing publisher sequence",
                "already settled tag",
                "ambiguous: 2; missing context: 2",
                "no pending subscription for consume-ok",
            ],
        ),
    ] {
        fs::write(&file, source).unwrap();
        for machine in [false, true] {
            let out = invoke(&sandbox, machine);
            assert_eq!(out.status.code(), Some(code), "{out:?}");
            assert!(out.stderr.is_empty());
            let text = String::from_utf8(out.stdout).unwrap();
            assert!(!text.contains("private"));
            if machine {
                let doc: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(doc["kind"], "amqp_evidence");
                assert_eq!(doc["schema_version"], 1);
                assert_eq!(doc["source_kind"], "amqp091_exchange_trace");
                assert_eq!(doc, json!(diagnose(source).unwrap()));
                if source == sample!("channels") {
                    let events = &doc["observations"][0]["events"];
                    assert_eq!(events[15]["request_indexes"], json!([2, 7]));
                    assert_eq!(events[16]["request_indexes"], json!([4, 9]));
                    assert_eq!(events[6]["frame"]["delivery_tag"], "1");
                }
            } else {
                for phrase in expected {
                    assert!(text.contains(phrase), "{phrase}: {text}");
                }
                assert!(text.contains("does not prove routing or consumption"));
            }
            assert_eq!(fs::read_to_string(&file).unwrap(), source);
            assert_runtime_roots_absent(&sandbox);
        }
    }
}

#[test]
fn reversed_confirms_and_cross_channel_redeliveries_survive_tag_reuse() {
    const N: usize = 16;
    let mut events = Vec::new();
    for epoch in 0..2 {
        let base = events.len();
        let mut push = |i: usize, frame: Value| {
            events.push(json!({"channel":i+1,"epoch":epoch,"frame":frame}));
        };
        for i in 0..N {
            push(
                i,
                json!({"type":"basic_consume","consumer_index":0,"no_ack":false,"no_wait":false}),
            );
            push(
                i,
                json!({"type":"basic_publish","mandatory":true,"confirm_mode":true,"publish_sequence":"1"}),
            );
        }
        for i in 0..N {
            push(i, json!({"type":"basic_consume_ok","consumer_index":0}));
            let mut delivery = json!({"type":"basic_deliver","consumer_index":0,"delivery_tag":"1","redelivered":epoch == 1});
            if epoch == 1 {
                let original = 2 * N + 2 * (N - 1 - i) + 1;
                delivery["redelivery_of"] = json!({"connection_index":0,"event_index":original});
            }
            push(i, delivery);
        }
        for i in (0..N).rev() {
            push(
                i,
                json!({"type":"basic_return","reply_code":312,"publish_event_index":base + 2*i + 1}),
            );
            push(
                i,
                json!({"type":"basic_ack","from":"broker","delivery_tag":"1","multiple":false}),
            );
            if epoch == 0 {
                push(
                    i,
                    json!({"type":"basic_reject","delivery_tag":"1","requeue":true}),
                );
            } else {
                push(
                    i,
                    json!({"type":"basic_ack","from":"client","delivery_tag":"1","multiple":false}),
                );
            }
            push(i, json!({"type":"channel_close"}));
        }
    }
    assert_eq!(events.len(), 256);
    let trace = json!({"kind":"amqp091_exchange_trace","schema_version":1,"connections":[{"events":events}]});
    let sandbox = Sandbox::new("amqp-reopen");
    fs::write(sandbox.path("private-report"), trace.to_string()).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &doc["exchange_summary"];
    assert_eq!(s["confirmed_returns"], 2 * N);
    assert_eq!(s["linked_redeliveries"], N);
    let r = &s["requests"];
    assert_eq!(r.as_array().unwrap().len(), 6 * N);
    for epoch in 0..2 {
        for i in 0..N {
            let first = epoch * 3 * N;
            let publish = &r[first + 2 * i + 1];
            let delivery = &r[first + 2 * N + i];
            let reverse = N - 1 - i;
            let response = epoch * 8 * N + 4 * N + 4 * reverse;
            assert_eq!(publish["return_event_index"], response);
            assert_eq!(publish["response_event_index"], response + 1);
            assert_eq!(delivery["response_event_index"], response + 2);
            assert_eq!(delivery["consume_request_index"], first + 2 * i);
            if epoch == 1 {
                let old = 2 * N + reverse;
                assert_eq!(delivery["redelivery_of_request_index"], old);
                assert_eq!(r[old]["redelivered_as_request_index"], first + 2 * N + i);
            }
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn rejects_untrusted_shapes_without_echoing_identifiers_or_creating_state() {
    let sandbox = Sandbox::new("amqp-invalid");
    let path = sandbox.path("private-report");
    let check = |error, category| {
        let output = invoke(&sandbox, true);
        assert!(output.stdout.is_empty());
        assert_machine_error(&output, error, category, false, 2);
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(!text.contains("private"));
        text
    };
    let io = || check("evidence_amqp_read_failed", "io");
    let invalid = || check("evidence_amqp_report_invalid", "input");
    io();
    fs::write(&path, [0xff]).unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for (pos, key) in [
        ("", "payload"),
        ("/connections/0", "remote_address"),
        ("/connections/0/events/0", "headers"),
        ("/connections/0/events/0/frame", "queue"),
        ("/connections/0/events/3/frame", "consumer_tag"),
        ("/connections/0/events/12/frame", "body"),
        ("/connections/0/events/12/frame/redelivery_of", "message_id"),
    ] {
        let mut doc: Value = serde_json::from_str(sample!("redelivery")).unwrap();
        doc.pointer_mut(pos).unwrap()[key] = json!("private-field");
        fs::write(&path, doc.to_string()).unwrap();
        invalid();
        let out = invoke(&sandbox, false);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    }
    let mut doc: Value = serde_json::from_str(sample!("channels")).unwrap();
    doc["connections"][0]["events"][3]["channel"] = json!(0);
    fs::write(&path, doc.to_string()).unwrap();
    assert!(invalid().contains("connections[0].events[3]"));
    #[cfg(unix)]
    {
        let target = sandbox.path("real");
        fs::write(&target, sample!("channels")).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}
