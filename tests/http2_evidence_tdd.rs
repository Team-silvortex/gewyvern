use gewyvern::evidence::Assessment;
use gewyvern::evidence::http2::{InputError, Report, diagnose};
use serde_json::{Value, json};

#[path = "http2_evidence_tdd/associations.rs"]
mod associations;
#[path = "http2_evidence_tdd/field.rs"]
mod field;
#[path = "http2_evidence_tdd/limits.rs"]
mod limits;

const SERVER: &str = include_str!("../docs/fixtures/http2-evidence-server-synthetic.json");
const RESETS: &str = include_str!("../docs/fixtures/http2-evidence-resets-synthetic.json");
const FLOW: &str = include_str!("../docs/fixtures/http2-evidence-flow-synthetic.json");
const PUSH: &str = include_str!("../docs/fixtures/http2-evidence-push-synthetic.json");
const GAPS: &str = include_str!("../docs/fixtures/http2-evidence-gaps-synthetic.json");
const ORDERED: &str = include_str!("../docs/fixtures/http2-evidence-ordered-synthetic.json");
const CONNECTION: &str = include_str!("../docs/fixtures/http2-evidence-connection-synthetic.json");
const UNRESOLVED: &str = include_str!("../docs/fixtures/http2-evidence-unresolved-synthetic.json");

fn fixture(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn read(doc: &Value) -> Report {
    diagnose(&doc.to_string()).unwrap()
}

fn bad(doc: &Value) {
    assert!(
        diagnose(&doc.to_string()).is_err(),
        "invalid input accepted: {doc}"
    );
}

fn changed(raw: &str, path: &str, replacement: Value) -> Value {
    let mut doc = fixture(raw);
    *doc.pointer_mut(path).unwrap() = replacement;
    doc
}

#[test]
fn capture_modes_never_infer_a_request_status_or_global_clock() {
    for raw in [SERVER, RESETS, FLOW, PUSH, GAPS] {
        let mut doc = fixture(raw);
        doc["summary"] = json!({"requests":1000,"status":418,"internal":"private-header"});
        doc["exchange_summary"] = json!({"complete": 37});
        let report = read(&doc);
        assert!(report.exchange_summary.is_none());
        let text = serde_json::to_string(&report).unwrap();
        for private in [
            "private-header",
            "example-private",
            "socket_cookie",
            "local_port",
            "45222",
            "request_headers_at",
            "modeled_credit_after",
            "peak_open_requests",
        ] {
            assert!(!text.contains(private), "{private}");
        }
        assert_eq!(report.scope_sha256.unwrap().len(), 64);
        assert_eq!(report.remote_tcp_port, Some(8080));
        assert!(report.observations.iter().all(|row| row.events.is_none()));
    }
    let r = diagnose(SERVER).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert!(r.observations[0].client.is_none());
    assert_eq!(r.totals.server.data.data_octets, 17);
    assert!(
        r.observations[0]
            .streams
            .iter()
            .all(|s| s.server.data.is_none())
    );
    assert_eq!(r.totals.server.goaways, 1);
    assert_eq!(r.totals.server.end_streams, 1);
}

#[test]
fn interleaving_is_a_data_subsequence_not_a_count_of_sockets_or_ids() {
    let r = diagnose(FLOW).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    let t = &r.totals;
    assert_eq!(
        (
            t.streams,
            t.multi_stream_connections,
            t.interleaved_data_connections
        ),
        (2, 1, 1)
    );
    let (client, server) = (&t.client, &t.server);
    assert_eq!(
        (
            client.connection_grants.increment_octets,
            client.stream_grants.increment_octets
        ),
        (37, 14)
    );
    assert_eq!(
        (
            server.data.data_octets,
            server.data.flow_controlled_octets,
            server.data.padding_overhead_octets
        ),
        (44, 46, 2)
    );
    assert_eq!(server.end_streams, 2);
    let rows = &r.observations[0].streams;
    for (row, id, body, grant, end) in [(&rows[0], 1, 25, 9, 3), (&rows[1], 3, 19, 5, 2)] {
        assert_eq!(row.stream_id, id);
        assert_eq!(row.server.data.unwrap().data_octets, body);
        assert!(row.server.granted_to_peer.is_none());
        assert_eq!(row.client.granted_to_peer.unwrap().increment_octets, grant);
        assert!(row.client.data.is_none());
        assert_eq!(row.server.end_stream_indexes, [end]);
    }
    let mut sequential = fixture(FLOW);
    let frames = sequential["connections"][0]["server"]["events"]
        .as_array_mut()
        .unwrap();
    frames[1..].rotate_right(1);
    let r = read(&sequential);
    assert_eq!(r.totals.multi_stream_connections, 1);
    assert_eq!(r.totals.interleaved_data_connections, 0);
}

#[test]
fn reset_sender_and_code_do_not_apply_to_siblings_or_the_next_socket() {
    let r = diagnose(RESETS).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(
        (
            r.totals.streams,
            r.totals.server.end_streams,
            r.totals.server.goaways
        ),
        (4, 2, 2)
    );
    assert_eq!(r.totals.client.resets_by_code[&8], 1);
    assert_eq!(r.totals.server.resets_by_code[&8], 1);
    let first = &r.observations[0].streams;
    let second = &r.observations[1].streams;
    assert_eq!(first[0].client.resets[0].event_index, 0);
    assert!(first[0].server.resets.is_empty());
    assert!(second[0].client.resets.is_empty());
    assert_eq!(second[0].server.resets[0].event_index, 1);
    assert!(first[1].server.resets.is_empty());
    assert_eq!(first[1].server.end_stream_indexes, [0]);
    assert_eq!(second[1].server.end_stream_indexes, [0]);
}

#[test]
fn a_bad_direction_does_not_destroy_the_surviving_half_or_the_next_socket() {
    let r = diagnose(GAPS).unwrap();
    assert_eq!(r.gap_connection_indexes, [0]);
    assert_eq!(r.assessment, Assessment::Gaps);
    let bad = r.observations[0].server.as_ref().unwrap();
    assert_eq!(
        bad.sequence_context.as_ref().unwrap().delta_from_expected,
        25
    );
    assert!(bad.events.is_empty() && bad.data_accounting.is_none());
    assert_eq!(r.totals.client.data.data_octets, 13);
    assert_eq!(r.totals.server.data.data_octets, 8);
    assert!(r.observations[0].streams[0].server.data.is_none());
    assert!(r.observations[1].streams[0].client.data.is_none());
    for outcome in [
        "partial_frame",
        "malformed_frame",
        "unsupported_type",
        "limit_reached",
        "segment_budget_exhausted",
        "read_failure",
        "invalid_map_record",
        "conflicting",
    ] {
        let direction = json!({"outcome":outcome,"payload_segments":1,"events":[]});
        let doc = changed(GAPS, "/connections/0/server", direction);
        assert_eq!(read(&doc).gap_connection_indexes, [0]);
    }
}

#[test]
fn push_uses_the_ack_round_at_the_promise_and_retains_parent_and_child() {
    let r = diagnose(PUSH).unwrap();
    assert_eq!(r.totals.server.promises, 1);
    let streams = &r.observations[0].streams;
    assert_eq!(streams[1].promised_by, Some(1));
    assert_eq!(streams[1].client.resets.len(), 1);
    assert_eq!(streams[0].server.end_stream_indexes, [1]);
    for (key, val) in [
        ("client_frames/0/round", json!(0)),
        ("pending_frames", json!(0)),
        ("acks_received", json!(255)),
        ("acknowledged_enabled", json!(true)),
        ("advertised_enabled", json!(true)),
        ("promises/0/acknowledged_round", json!(2)),
        ("promises/0/evidence", json!("acknowledged_disabled")),
        ("promises/0/promised_stream_id", json!(4)),
        ("promises/0/parent_stream_id", json!(3)),
        ("promises", json!([])),
    ] {
        bad(&changed(
            PUSH,
            &format!("/connections/0/push_settings/{key}"),
            val,
        ));
    }
    let mut doc = fixture(PUSH);
    doc["connections"][0]["push_settings"]["client_frames"][2]
        .as_object_mut()
        .unwrap()
        .remove("enable_push");
    bad(&doc);
    for status in ["unmatched_ack", "invalid_map_record"] {
        let mut doc = changed(
            PUSH,
            "/connections/0/push_settings",
            json!({"status":status}),
        );
        bad(&doc);
        doc["incomplete"] = json!(true);
        let r = read(&doc);
        assert_eq!(r.gap_connection_indexes, [0]);
        assert_eq!(r.totals.server.promises, 1);
    }
    let mut doc = changed(
        PUSH,
        "/connections/0/push_settings",
        json!({"status":"unavailable"}),
    );
    doc["incomplete"] = json!(true);
    bad(&doc);
    doc["connections"][0]["client"] = json!({"outcome":"not_observed","events":[]});
    assert_eq!(read(&doc).totals.server.promises, 1);
}

#[test]
fn no_primary_observations_is_not_success_or_a_loss_claim() {
    for raw in [SERVER, RESETS, FLOW, PUSH, ORDERED] {
        let mut doc = changed(raw, "/connections", json!([]));
        assert_eq!(read(&doc).assessment, Assessment::NoObservations);
        if raw != ORDERED {
            doc["counters"]["invalid_packets"] = json!(1);
            bad(&doc);
            doc["incomplete"] = json!(true);
            let r = read(&doc);
            assert_eq!(r.assessment, Assessment::Gaps);
            assert!(r.gap_connection_indexes.is_empty());
        }
    }
    let bare = json!({"outcome":"framed","payload_segments":1,"events":[]});
    let mut doc = changed(FLOW, "/connections/0/server", bare.clone());
    doc["connections"][0]["client"] = bare;
    assert_eq!(read(&doc).assessment, Assessment::NoObservations);
}
