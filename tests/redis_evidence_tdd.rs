use gewyvern::evidence::Assessment;
use gewyvern::evidence::redis::{InputError, MAX_REPORT_BYTES, Report, diagnose};
use serde_json::{Value, json};

#[path = "redis_evidence_tdd/associations.rs"]
mod associations;

#[path = "redis_evidence_tdd/capacity.rs"]
mod capacity;

const PIPELINE: &str = include_str!("../docs/fixtures/redis-evidence-pipeline-synthetic.json");
const TIMING: &str = include_str!("../docs/fixtures/redis-evidence-timing-synthetic.json");
const PARTIAL: &str = include_str!("../docs/fixtures/redis-evidence-partial-synthetic.json");
const LOSS: &str = include_str!("../docs/fixtures/redis-evidence-loss-synthetic.json");

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn read(input: &Value) -> Report {
    diagnose(&input.to_string()).unwrap()
}

fn reject(input: &Value) {
    assert!(
        diagnose(&input.to_string()).is_err(),
        "unexpectedly accepted {input}"
    );
}

#[test]
fn pipeline_retains_order_and_counts_wire_shapes_not_inferred_commands() {
    let mut input = fixture(PIPELINE);
    input["summary"] = json!({"errors":200,"command":"private-claim"});
    let report = read(&input);
    assert_eq!(report.assessment, Assessment::Observed);
    assert_eq!(report.max_replies_per_segment, 10);
    assert_eq!(report.batched_connection_indexes, [0]);
    assert_eq!(report.observations.len(), 1);
    let counts = &report.replies;
    assert_eq!(
        (counts.top_level, counts.simple_strings, counts.integers),
        (10, 2, 1)
    );
    assert_eq!((counts.errors, counts.array_error_frames), (1, Some(2)));
    assert_eq!(
        (
            counts.bulk_strings,
            counts.bulk_bytes,
            counts.zero_byte_bulk,
            counts.null_bulk
        ),
        (2, 17, 1, 1)
    );
    assert_eq!(
        (counts.arrays, counts.empty_arrays, counts.null_arrays),
        (2, 1, 1)
    );
    let output = json!(report);
    assert_eq!(
        output["error_examples"],
        json!([
            {"connection_index":0,"reply_index":2,"location":"top_level","error_frames":1},
            {"connection_index":0,"reply_index":5,"location":"inside_array","error_frames":2}
        ])
    );
    assert!(output.get("timing_summary").is_none());
    assert!(!output.to_string().contains("private"));
    for (index, mut frame) in input["connections"][0]["replies"]
        .as_array()
        .unwrap()
        .iter()
        .cloned()
        .enumerate()
    {
        frame["reply_index"] = json!(index);
        assert_eq!(output["observations"][0]["replies"][index], frame);
    }
}

#[test]
fn historical_array_without_leaf_count_remains_unknown_in_both_orders() {
    for index in [5, 6] {
        let mut input = fixture(PIPELINE);
        input["connections"][0]["replies"][index]
            .as_object_mut()
            .unwrap()
            .remove("error_frames");
        let report = read(&input);
        assert_eq!(report.assessment, Assessment::Gaps);
        assert!(!report.incomplete);
        assert_eq!(report.replies.array_error_frames, None);
        assert_eq!(report.replies.arrays_without_error_count, 1);
        assert_eq!(report.replies.errors, 1);
        assert!(json!(report)["observations"][0]["replies"][index]["error_frames"].is_null());
    }
}

#[test]
fn only_bounded_canonical_shapes_are_accepted() {
    for bad in [
        json!(["error"]),
        json!({"type":"unknown"}),
        json!({"type":"error","bytes":0}),
        json!({"type":"error","message":"private"}),
        json!({"type":"null_bulk","bytes":null}),
        json!({"type":"bulk_string"}),
        json!({"type":"bulk_string","bytes":16777217}),
        json!({"type":"bulk_string","bytes":17,"value":"private"}),
        json!({"type":"null_array","elements":0}),
        json!({"type":"array","elements":129}),
        json!({"type":"array","elements":1,"error_frames":129}),
        json!({"type":"array","elements":0,"error_frames":1}),
        json!({"type":"array","elements":1,"error_frames":null}),
    ] {
        let mut input = fixture(PIPELINE);
        input["connections"][0]["replies"][2] = bad;
        reject(&input);
    }
    let mut valid = fixture(PIPELINE);
    valid["connections"][0]["replies"][5] =
        json!({"type":"array","elements":128,"error_frames":16384});
    reject(&valid);
    valid["connections"][0]["server_payload_segments"] = json!(128);
    valid["connections"][0]["max_replies_per_segment"] = json!(5);
    assert_eq!(read(&valid).replies.array_error_frames, Some(16384));
    assert!(
        diagnose(&PIPELINE.replacen("\"bytes\": 17", "\"bytes\": 17,\"bytes\": 0", 1)).is_err()
    );
    assert_eq!(
        diagnose(&" ".repeat(MAX_REPORT_BYTES as usize + 1)).unwrap_err(),
        InputError::TooLarge
    );
}

#[test]
fn rejects_false_coverage_wrong_sources_and_ambiguous_socket_identity() {
    for (pointer, bad) in [
        ("/schema_version", json!(2)),
        ("/remote_tcp_port", json!(0)),
        ("/scope", json!("ipv4_loopback_client_bidirectional")),
        ("/kind", json!("redis_resp2_request_timing")),
        ("/cgroup", json!("relative")),
        ("/connections/0/socket_cookie", json!("084035001")),
        ("/connections/0/socket_cookie", json!("0")),
        ("/connections/0/local_port", json!(0)),
        ("/connections/0/max_replies_per_segment", json!(9)),
        ("/connections/0/max_replies_per_segment", json!(11)),
        ("/connections/0/server_payload_segments", json!(0)),
        ("/connections/0/outcome", json!("partial_frame")),
        ("/counters/invalid_packets", json!(1)),
        ("/incomplete", json!(true)),
    ] {
        let mut input = fixture(PIPELINE);
        *input.pointer_mut(pointer).unwrap() = bad;
        reject(&input);
    }
    let mut input = fixture(PIPELINE);
    input["connections"][0]["timing"] = fixture(TIMING)["connections"][1]["timing"].take();
    reject(&input);
    let mut input = fixture(TIMING);
    input["connections"][1]["socket_cookie"] = input["connections"][0]["socket_cookie"].clone();
    reject(&input);
    let mut input = fixture(PIPELINE);
    input["connections"] = json!([]);
    assert_eq!(read(&input).assessment, Assessment::NoObservations);
    input["incomplete"] = json!(true);
    input["counters"]["admission_failures"] = json!(1);
    assert_eq!(read(&input).assessment, Assessment::Gaps);
}

#[test]
fn withheld_sockets_suppress_the_entire_prefix_not_other_connections() {
    for fault in [
        "partial_frame",
        "conflicting",
        "sequence_discontinuity",
        "malformed_frame",
        "unsupported_type",
        "limit_reached",
        "segment_budget_exhausted",
        "array_depth_exceeded",
        "read_failure",
        "invalid_map_record",
    ] {
        let mut input = fixture(PARTIAL);
        input["connections"][0]["outcome"] = json!(fault);
        let r = read(&input);
        assert_eq!(r.assessment, Assessment::Gaps);
        assert_eq!(r.gap_connection_indexes, [0]);
        assert_eq!(r.replies.top_level, 3);
        assert_eq!(r.replies.bulk_bytes, 17);
        assert_eq!(r.max_replies_per_segment, 1);
        let timing = r.timing_summary.unwrap();
        assert_eq!(timing.uncorrelated_replies, 2);
        assert_eq!(timing.elapsed_ns.samples, 1);
        assert_eq!(timing.elapsed_ns.slowest.unwrap().connection_index, 2);
        input["connections"][0]["replies"] = json!([{"type":"error"}]);
        reject(&input);
    }
}
