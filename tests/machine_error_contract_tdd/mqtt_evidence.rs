use super::*;
use gewyvern::evidence::mqtt::{MAX_REPORT_BYTES, diagnose};
use serde_json::{Value, json};

const BACKEND: &str = include_str!("../../docs/fixtures/mqtt-evidence-backend-synthetic.json");
const RESUME: &str = include_str!("../../docs/fixtures/mqtt-evidence-resume-synthetic.json");

fn report(sandbox: &Sandbox, json: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("broken"))
        .args(["evidence", "mqtt", "--report"])
        .arg(sandbox.path("private-report"));
    if json {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn help_and_option_errors_are_available_before_bootstrap() {
    evidence_cli::assert_report_options("mqtt");
}

#[test]
fn only_ordered_qos2_handshakes_complete_at_every_reconnect_boundary() {
    let sandbox = Sandbox::new("mqtt-permutations");
    for (sender, receiver) in [("client", "broker"), ("broker", "client")] {
        let controls = [
            json!({"from":receiver,"frame":{"type":"pubrec","packet_id":1}}),
            json!({"from":sender,"frame":{"type":"pubrel","packet_id":1}}),
            json!({"from":receiver,"frame":{"type":"pubcomp","packet_id":1}}),
        ];
        let mut rows = Vec::new();
        let mut expected = Vec::new();
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            for cut in 0..=3 {
                let tag = expected.len() + 1;
                expected.push((order == [0, 1, 2], cut));
                for resume in [false, true] {
                    let mut events = vec![json!({"from":"broker","frame":{
                        "type":"connack","return_code":0,"session_present":resume
                    }})];
                    let span = if resume {
                        &order[cut..]
                    } else {
                        events.push(json!({"from":sender,"frame":{
                            "type":"publish","qos":2,"packet_id":1,
                            "retain":false,"dup":false,"payload_bytes":0
                        }}));
                        &order[..cut]
                    };
                    events.extend(span.iter().map(|&j| controls[j].clone()));
                    rows.push(json!({"session_tag":tag,"clean_session":false,"events":events}));
                }
            }
        }
        let input = json!({"kind":"mqtt311_exchange_trace","schema_version":1,"connections":rows});
        fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
        let out = report(&sandbox, true);
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stderr.is_empty());
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        let s = &result["exchange_summary"];
        assert_eq!(s["linked_resumptions"], 24);
        assert_eq!(s["completed_qos2"], 4);
        assert_eq!(s["completed_across_connections"], 3);
        assert_eq!(s["pending"], 20);
        for (i, (ordered, cut)) in expected.into_iter().enumerate() {
            let t = &s["transactions"][i];
            assert_eq!(t["publisher"], sender);
            assert_eq!(t["publish"]["connection_index"], 2 * i);
            assert_eq!(t["state"] == "complete", ordered);
            if ordered {
                assert_eq!(
                    t["completed_at"]["connection_index"],
                    2 * i + usize::from(cut < 3)
                );
                assert_eq!(
                    t["completed_at"]["event_index"],
                    if cut == 3 { 4 } else { 3 - cut }
                );
            } else {
                assert!(t.get("completed_at").is_none());
            }
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn documented_minimal_trace_runs_without_a_broker() {
    let sandbox = Sandbox::new("mqtt-docs");
    let example = include_str!("../../docs/mqtt-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    fs::write(sandbox.path("private-report"), example).unwrap();
    let out = report(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty());
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["exchange_summary"]["completed_qos1"], 1);
    assert_eq!(
        result["observations"][0]["events"][2]["transaction_index"],
        0
    );
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn late_controls_do_not_disappear_behind_healthy_resumptions() {
    let sandbox = Sandbox::new("mqtt-late");
    let mut doc: Value = serde_json::from_str(RESUME).unwrap();
    let mut rows = vec![doc["connections"][0].clone()];
    rows[0]["events"].as_array_mut().unwrap().truncate(1);
    let mut reconnect = doc["connections"][1].clone();
    reconnect["events"].as_array_mut().unwrap().truncate(1);
    rows.extend(vec![reconnect; 63]);
    rows[63]["events"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"broker","frame":{"type":"pubcomp","packet_id":55}}));
    doc["connections"] = Value::Array(rows);
    fs::write(sandbox.path("private-report"), doc.to_string()).unwrap();
    let out = report(&sandbox, false);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("connections[63].events[1] PUBCOMP id 55 Unmatched"));
    assert_eq!(text.matches("CONNACK: code 0").count(), 5);
    let out = report(&sandbox, true);
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["gap_connection_indexes"], json!([63]));
    assert_eq!(json["exchange_summary"]["linked_resumptions"], 63);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn text_and_json_distinguish_observation_from_attribution_without_exposing_identity() {
    let sandbox = Sandbox::new("mqtt-offline");
    fs::write(sandbox.path("broken"), "not configuration").unwrap();
    let mut v: Value = serde_json::from_str(BACKEND).unwrap();
    v["summary"] = json!({"client_id":"private", "completed_qos2":99143, "payload":"private"});
    let backend = v.to_string();
    v["connections"] = json!([]);
    let empty = v.to_string();
    for (raw, exit, snippets) in [
        (
            backend.as_str(),
            0,
            &[
                "frames: 13",
                "Session Present: 1",
                "refused: 1",
                "Broker frames only",
                "PUBACK/PUBREC/PUBREL/PUBCOMP: 1/1/1/1",
                "CONNACK: code 5",
            ][..],
        ),
        (
            RESUME,
            0,
            &[
                "2 linked resumptions",
                "completed QoS 1/2: 1/1",
                "1 across connections",
                "Linked PUBLISH retries: 1",
                "repeated PUBREC/PUBREL: 0/1",
                "connections[2].events[2]",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/mqtt-evidence-duplex-synthetic.json"),
            0,
            &[
                "completed QoS 1/2: 1/2",
                "repeated PUBREC/PUBREL: 1/0",
                "Client QoS 1 id 42",
                "Broker QoS 2 id 42",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/mqtt-evidence-reset-synthetic.json"),
            3,
            &[
                "session reset: 1",
                "unmatched controls: 1",
                "completed QoS 1/2: 1/0",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/mqtt-evidence-unresolved-synthetic.json"),
            3,
            &[
                "1 without prior context",
                "Pending: 1",
                "ambiguous: 1",
                "wrong stage: 1",
                "first seen with DUP: 1",
            ][..],
        ),
        (
            include_str!("../../docs/fixtures/mqtt-evidence-gaps-synthetic.json"),
            3,
            &["partial_frame (gap)", "limit_reached (gap)", "1 unanchored"][..],
        ),
        (empty.as_str(), 3, &["no frames observed"][..]),
    ] {
        let path = sandbox.path("private-report");
        fs::write(&path, raw).unwrap();
        let human = report(&sandbox, false);
        let machine = report(&sandbox, true);
        for out in [&human, &machine] {
            assert_eq!(out.status.code(), Some(exit), "{out:?}");
            assert!(out.stderr.is_empty());
            let text = String::from_utf8_lossy(&out.stdout);
            for hidden in [
                "private",
                "cgroup",
                "7640410",
                "49101",
                "1047450",
                "99143",
                "client_id",
                "session_tag",
                "socket_cookie",
                "local_port",
            ] {
                assert!(!text.contains(hidden), "{hidden}");
            }
        }
        let text = String::from_utf8(human.stdout).unwrap();
        for snippet in snippets {
            assert!(text.contains(snippet), "{snippet}: {text}");
        }
        let result: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(result["schema_version"], 1);
        assert_eq!(result["kind"], "mqtt_evidence");
        assert_eq!(result, json!(diagnose(raw).unwrap()));
        assert_eq!(fs::read_to_string(path).unwrap(), raw);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn bad_files_and_late_errors_emit_no_partial_report_or_input_text() {
    let sandbox = Sandbox::new("mqtt-input");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let out = report(&sandbox, true);
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, code, category, false, 2);
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(!text.contains("private") && !text.contains("1047450"));
        text
    };
    let io = || check("evidence_mqtt_read_failed", "io");
    let invalid = || check("evidence_mqtt_report_invalid", "input");
    io();
    fs::write(&path, b"\xff").unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for raw in [
        BACKEND.replace(
            "\"type\":\"publish\"",
            "\"type\":\"publish\",\"topic\":\"private\"",
        ),
        RESUME.replace(
            "\"type\":\"pubcomp\"",
            "\"type\":\"pubcomp\",\"payload\":\"private\"",
        ),
        RESUME.replace(
            "\"type\":\"pingresp\"",
            "\"type\":\"pingresp\",\"client_id\":\"private\"",
        ),
        RESUME.replace("\"from\":\"client\"", "\"from\":\"private\""),
        RESUME.replace(
            "\"clean_session\": false",
            "\"clean_session\": false,\"username\":\"private\"",
        ),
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
        RESUME.replace(
            "\"type\":\"pubcomp\",\"packet_id\":2",
            "\"type\":\"pubcomp\",\"packet_id\":0",
        ),
    )
    .unwrap();
    assert!(invalid().contains("connections[2].events[2]"));
    #[cfg(unix)]
    {
        let target = sandbox.path("real");
        fs::write(&target, RESUME).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(target, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}
