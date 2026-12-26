use gewyvern::evidence::Assessment;
use gewyvern::evidence::mqtt::{
    InputError, MAX_REPORT_BYTES, Position, Relation, Report, Side, State, diagnose,
};
use serde_json::{Value, json};

#[path = "mqtt_evidence_tdd/associations.rs"]
mod associations;
#[path = "mqtt_evidence_tdd/field.rs"]
mod field;
#[path = "mqtt_evidence_tdd/limits.rs"]
mod limits;

const BACKEND: &str = include_str!("../docs/fixtures/mqtt-evidence-backend-synthetic.json");
const GAPS: &str = include_str!("../docs/fixtures/mqtt-evidence-gaps-synthetic.json");
const RESUME: &str = include_str!("../docs/fixtures/mqtt-evidence-resume-synthetic.json");
const DUPLEX: &str = include_str!("../docs/fixtures/mqtt-evidence-duplex-synthetic.json");
const RESET: &str = include_str!("../docs/fixtures/mqtt-evidence-reset-synthetic.json");
const UNRESOLVED: &str = include_str!("../docs/fixtures/mqtt-evidence-unresolved-synthetic.json");

fn fixture(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn read(v: &Value) -> Report {
    diagnose(&v.to_string()).unwrap()
}

#[track_caller]
fn reject(v: &Value) {
    assert!(diagnose(&v.to_string()).is_err(), "accepted invalid input");
}

fn trace(rows: Vec<Value>) -> Value {
    json!({"schema_version":1,"kind":"mqtt311_exchange_trace","connections":rows})
}

fn row(tag: u32, present: bool, events: Vec<Value>) -> Value {
    let mut items = vec![json!({"from":"broker","frame":{
        "type":"connack","return_code":0,"session_present":present
    }})];
    items.extend(events);
    json!({"session_tag":tag,"clean_session":false,"events":items})
}

fn publish(from: &str, qos: u8, id: u16, dup: bool) -> Value {
    json!({"from":from,"frame":{
        "type":"publish","qos":qos,"packet_id":id,"dup":dup,"retain":false,"payload_bytes":10
    }})
}

fn control(from: &str, kind: &str, id: u16) -> Value {
    json!({"from":from,"frame":{"type":kind,"packet_id":id}})
}

#[test]
fn broker_facts_are_per_socket_and_cannot_certify_transactions() {
    let mut v = fixture(BACKEND);
    v["summary"] = json!({"completed_qos2": 181, "topics":["private"]});
    let r = read(&v);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.scope_sha256.as_ref().unwrap().len(), 64);
    assert_eq!(r.remote_tcp_port, Some(1883));
    assert_eq!(r.incomplete, Some(false));
    assert!(r.exchange_summary.is_none());
    assert_eq!(r.by_outcome["framed"], 3);
    let t = &r.totals;
    assert_eq!(
        (t.frames, t.accepted, t.session_present, t.refused),
        (13, 2, 1, 1)
    );
    assert_eq!(t.refusals_by_code[&5], 1);
    assert_eq!(t.publishes_by_qos, [1, 0, 2]);
    assert_eq!(
        (
            t.dup_publishes,
            t.retained_publishes,
            t.publish_payload_bytes
        ),
        (1, 1, 196608)
    );
    assert_eq!((t.puback, t.pubrec, t.pubrel, t.pubcomp), (1, 1, 1, 1));
    assert_eq!(
        (t.suback, t.refused_filters, t.unsuback, t.pingresp),
        (1, 1, 1, 1)
    );
    let mut out = json!(r);
    for (i, obs) in r.observations.iter().enumerate() {
        assert_eq!(obs.server_payload_segments, Some([5, 4, 1][i]));
        for (j, e) in obs.events.iter().enumerate() {
            assert_eq!(json!(e.frame), v["connections"][i]["events"][j]);
            assert_eq!(e.from, Side::Broker);
            assert_eq!(e.event_index, j);
            assert_eq!(e.transaction_index, None);
            assert_eq!(e.relation, None);
        }
    }
    v["connections"].as_array_mut().unwrap().reverse();
    out["observations"].as_array_mut().unwrap().reverse();
    assert_eq!(json!(read(&v)), out);
}

#[test]
fn coverage_is_recomputed_including_empty_sockets_and_counter_only_gaps() {
    let mut v = fixture(GAPS);
    let r = read(&v);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [1, 2]);
    assert_eq!((r.totals.frames, r.totals.pubrec), (2, 1));
    v["incomplete"] = json!(false);
    reject(&v);
    v["incomplete"] = json!(true);
    v["connections"] = json!([]);
    let r = read(&v);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert!(r.gap_connection_indexes.is_empty());
    v["counters"]["unanchored_payload_packets"] = json!(0);
    reject(&v);
    v["incomplete"] = json!(false);
    for doc in [v, trace(vec![])] {
        let r = read(&doc);
        assert_eq!(r.assessment, Assessment::NoObservations);
        assert_eq!((r.connections, r.totals.frames), (0, 0));
    }
}

#[test]
fn a_fault_cannot_retain_a_plausible_prefix_or_claim_clean_coverage() {
    for outcome in [
        "malformed_frame",
        "unsupported_type",
        "limit_reached",
        "segment_budget_exhausted",
        "read_failure",
        "sequence_discontinuity",
        "invalid_map_record",
        "conflicting",
        "partial_frame",
    ] {
        let mut v = fixture(BACKEND);
        v["connections"][1]["outcome"] = json!(outcome);
        v["incomplete"] = json!(true);
        reject(&v);
        v["connections"][1]["events"] = json!([]);
        assert_eq!(read(&v).gap_connection_indexes, [1]);
        v["incomplete"] = json!(false);
        reject(&v);
    }
}

#[test]
fn trace_and_broker_shapes_do_not_substitute_for_each_other() {
    for (source, key, value) in [
        (BACKEND, "kind", json!("mqtt311_exchange_trace")),
        (RESUME, "kind", json!("mqtt311_broker_frames")),
        (BACKEND, "kind", json!("mqtt_evidence")),
        (
            BACKEND,
            "scope",
            json!("ipv4_loopback_client_bidirectional"),
        ),
        (BACKEND, "cgroup", json!("relative")),
        (BACKEND, "cgroup", json!("/a\nb")),
        (BACKEND, "cgroup", json!(format!("/{}", "x".repeat(4096)))),
        (BACKEND, "remote_tcp_port", json!(0)),
        (RESUME, "summary", json!({})),
        (RESUME, "schema_version", json!(2)),
        (BACKEND, "connections", json!([[]])),
        (RESUME, "connections", json!([[]])),
    ] {
        let mut v = fixture(source);
        v[key] = value;
        reject(&v);
    }
    for (source, key, value) in [
        (BACKEND, "socket_cookie", json!("076404101")),
        (BACKEND, "socket_cookie", json!("76404102")),
        (BACKEND, "local_port", json!(0)),
        (BACKEND, "server_payload_segments", json!(0)),
        (BACKEND, "max_replies_per_segment", json!(1)),
        (BACKEND, "session_tag", json!(4)),
        (BACKEND, "events", json!([])),
        (RESUME, "session_tag", json!(0)),
        (RESUME, "client_id", json!("private")),
        (RESUME, "events", json!([])),
        (RESUME, "events", json!([[]])),
        (RESUME, "events", json!([{"from":"broker","frame":[]}])),
    ] {
        let mut v = fixture(source);
        v["connections"][0][key] = value;
        reject(&v);
    }
    assert_eq!(
        diagnose(&json!(read(&fixture(BACKEND))).to_string()).unwrap_err(),
        InputError::InvalidReport
    );
}

#[test]
fn connack_is_unique_first_and_terminal_on_refusal() {
    let mut conn = fixture(BACKEND)["connections"][0].clone();
    let events = conn["events"].take();
    let ok = events[0].clone();
    let refuse = json!({"type":"connack","return_code":5,"session_present":false});
    let mut v = fixture(BACKEND);
    for invalid in [
        json!([events[1]]),
        json!([ok, ok]),
        json!([refuse, events[1]]),
        json!([{"type":"connack","return_code":1,"session_present":true}]),
        json!([{"type":"connack","return_code":6,"session_present":false}]),
    ] {
        v["connections"][0]["events"] = invalid;
        reject(&v);
    }
    for code in 1..=5 {
        let mut r = row(3, false, vec![]);
        r["events"][0]["frame"]["return_code"] = json!(code);
        let report = read(&trace(vec![r]));
        assert_eq!(report.assessment, Assessment::Observed);
        assert_eq!(report.totals.refusals_by_code[&code], 1);
    }
    let mut clean = row(1, true, vec![]);
    clean["clean_session"] = json!(true);
    reject(&trace(vec![clean]));
    let mut wrong = row(1, false, vec![]);
    wrong["events"][0]["from"] = json!("client");
    reject(&trace(vec![wrong]));
}

#[test]
fn packet_shapes_and_lengths_are_checked_before_counting() {
    let mut v = fixture(BACKEND);
    for (j, key, val) in [
        (0, "topic", json!("private")),
        (1, "codes", json!([])),
        (1, "codes", json!([3])),
        (1, "codes", json!([1, 1, 1, 1, 1, 1, 1, 1, 1])),
        (1, "packet_id", json!(0)),
        (2, "packet_id", json!(2)),
        (2, "dup", json!(true)),
        (3, "packet_id", Value::Null),
        (3, "packet_id", json!(0)),
        (3, "qos", json!(3)),
        (3, "payload", json!("private")),
        (3, "packet_id", json!(65536)),
        (4, "packet_id", json!(0)),
        (5, "packet_id", json!(0)),
        (6, "packet_id", json!(0)),
        (7, "packet_id", json!(1)),
    ] {
        let mut invalid = v.clone();
        invalid["connections"][0]["events"][j][key] = val;
        reject(&invalid);
    }
    for (j, max) in [(2, 1048573), (3, 1048571)] {
        v["connections"][0]["events"][j]["payload_bytes"] = json!(max);
        read(&v);
        v["connections"][0]["events"][j]["payload_bytes"] = json!(max + 1);
        reject(&v);
        v["connections"][0]["events"][j]["payload_bytes"] = json!(0);
    }
    v["connections"][0]["events"][1]["codes"] = json!([0, 1, 2, 128, 0, 1, 2, 128]);
    assert_eq!(read(&v).totals.refused_filters, 2);
    v["connections"][0]["events"][2]
        .as_object_mut()
        .unwrap()
        .remove("packet_id");
    reject(&v);
    for bad in [
        BACKEND.replacen(
            "\"type\":\"publish\"",
            "\"type\":\"publish\",\"type\":\"publish\"",
            1,
        ),
        BACKEND.replacen("\"packet_id\":9", "\"packet_id\":9,\"packet_id\":9", 1),
        RESUME.replacen(
            "\"from\":\"client\"",
            "\"from\":\"client\",\"from\":\"client\"",
            1,
        ),
    ] {
        assert!(diagnose(&bad).is_err());
    }
}
