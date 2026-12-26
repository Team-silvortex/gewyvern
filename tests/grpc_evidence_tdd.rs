use gewyvern::evidence::Assessment;
use gewyvern::evidence::grpc::{InputError, Outcome, Report, Scope, StatusSource, diagnose};
use gewyvern::evidence::http2::{self, Issue, Side, State};
use serde_json::{Value, json};

#[path = "grpc_evidence_tdd/association.rs"]
mod association;
#[path = "grpc_evidence_tdd/framing.rs"]
mod framing;
#[path = "grpc_evidence_tdd/limits.rs"]
mod limits;

const STATUS: &str = include_str!("../docs/fixtures/grpc-evidence-status-synthetic.json");
const STREAMING: &str = include_str!("../docs/fixtures/grpc-evidence-streaming-synthetic.json");
const RESETS: &str = include_str!("../docs/fixtures/grpc-evidence-resets-synthetic.json");
const UNRESOLVED: &str = include_str!("../docs/fixtures/grpc-evidence-unresolved-synthetic.json");
const PARTIAL: &str = include_str!("../docs/fixtures/grpc-evidence-partial-synthetic.json");

fn fixture(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}
fn read(doc: &Value) -> Report {
    diagnose(&doc.to_string()).unwrap()
}
fn invalid(doc: &Value) {
    assert!(diagnose(&doc.to_string()).is_err(), "accepted {doc}");
}
fn trace(events: Vec<Value>) -> Value {
    json!({"kind":"grpc_exchange_trace","schema_version":1,"connections":[{"events":events}]})
}
fn open(id: u32) -> Value {
    json!({"from":"client","frame":{"type":"request_headers","stream_id":id,"end_stream":false},"grpc_request":true})
}
fn response(id: u32, http: u16, end: bool) -> Value {
    json!({"from":"server","frame":{"type":"response_headers","stream_id":id,"status":http,"end_stream":end}})
}
fn immediate(id: u32, http: u16, code: u8) -> Value {
    let mut event = response(id, http, true);
    event["grpc_status"] = json!(code);
    event
}
fn trailers(id: u32, code: u8) -> Value {
    json!({"from":"server","frame":{"type":"trailers","stream_id":id},"grpc_status":code})
}
fn reset(from: &str, id: u32, code: u32) -> Value {
    json!({"from":from,"frame":{"type":"rst_stream","stream_id":id,"error_code":code}})
}
fn data(from: &str, id: u32, n: u32, end: bool, lengths: &[u32]) -> Value {
    let headers = lengths
        .iter()
        .map(|&v| json!({"compressed":false,"message_octets":v}))
        .collect::<Vec<_>>();
    json!({"from":from,"frame":{"type":"data","stream_id":id,"end_stream":end,
        "data_octets":n,"flow_controlled_octets":n},"message_headers":headers})
}
fn sent(id: u32) -> Value {
    data("client", id, 6, true, &[1])
}

#[test]
fn three_http_200s_include_two_different_errors_and_one_explicit_ok() {
    let r = diagnose(STATUS).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.scope, Scope::GrpcExchange);
    assert_eq!(
        (r.kind, r.source_kind, r.schema_version),
        ("grpc_evidence", "grpc_exchange_trace", 1)
    );
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.http_200_rpc_error_indexes, [0, 1]);
    assert_eq!(
        (
            s.requests.len(),
            s.status_ok,
            s.status_error,
            s.http_200_rpc_errors,
            s.trailers_only
        ),
        (3, 1, 2, 2, 1)
    );
    assert_eq!(json!(s.by_grpc_status), json!({"0":1,"13":1,"14":1}));
    for (i, id, code, label, at) in [
        (0, 1, 13, "INTERNAL", 8),
        (1, 3, 14, "UNAVAILABLE", 5),
        (2, 5, 0, "OK", 13),
    ] {
        let q = &s.requests[i];
        assert_eq!(
            (
                q.stream_id,
                q.http_status,
                q.grpc_status,
                q.grpc_status_name,
                q.status_at
            ),
            (id, Some(200), Some(code), Some(label), Some(at))
        );
        assert_eq!(
            q.outcome,
            if code == 0 {
                Outcome::StatusOk
            } else {
                Outcome::StatusError
            }
        );
        assert_eq!(
            q.status_source,
            Some(if i == 1 {
                StatusSource::TrailersOnly
            } else {
                StatusSource::Trailers
            })
        );
        assert_eq!(
            r.transport.observations[0].events.as_ref().unwrap()[at].request_index,
            Some(i)
        );
    }
    let h = r.transport.exchange_summary.unwrap();
    assert_eq!((h.peak_open_requests, h.complete, h.reset), (2, 3, 0));
    assert_eq!(h.requests[0].informational_at, [4]);
    assert_eq!(h.requests[0].response_headers_at, Some(6));
    assert_eq!(s.requests[0].server.messages.len(), 1);
    assert!(s.requests[1].server.messages.is_empty());
}

#[test]
fn every_defined_status_keeps_its_name_and_only_nonzero_on_200_counts_as_a_mismatch() {
    let names = [
        "OK",
        "CANCELLED",
        "UNKNOWN",
        "INVALID_ARGUMENT",
        "DEADLINE_EXCEEDED",
        "NOT_FOUND",
        "ALREADY_EXISTS",
        "PERMISSION_DENIED",
        "RESOURCE_EXHAUSTED",
        "FAILED_PRECONDITION",
        "ABORTED",
        "OUT_OF_RANGE",
        "UNIMPLEMENTED",
        "INTERNAL",
        "UNAVAILABLE",
        "DATA_LOSS",
        "UNAUTHENTICATED",
    ];
    for http in [200, 204, 404, 503] {
        let mut events = Vec::new();
        for code in 0..=16 {
            let id = 2 * u32::from(code) + 1;
            events.extend([open(id), sent(id), immediate(id, http, code)]);
        }
        let r = read(&trace(events));
        let s = r.exchange_summary.unwrap();
        assert_eq!((s.status_ok, s.status_error, s.trailers_only), (1, 16, 17));
        assert_eq!(s.http_200_rpc_errors, if http == 200 { 16 } else { 0 });
        assert_eq!(s.by_grpc_status.len(), 17);
        for (q, label) in s.requests.iter().zip(names) {
            assert_eq!(q.http_status, Some(http));
            assert_eq!(q.grpc_status_name, Some(label));
        }
    }
    assert_eq!(gewyvern::evidence::grpc::status_name(17), None);
}

#[test]
fn an_http_end_without_a_terminal_code_never_becomes_ok_or_a_synthesized_error() {
    for mut end in [
        vec![response(1, 200, true)],
        vec![response(1, 503, true)],
        vec![response(1, 200, false), data("server", 1, 0, true, &[])],
        vec![
            response(1, 200, false),
            json!({"from":"server","frame":{"type":"trailers","stream_id":1}}),
        ],
    ] {
        let mut events = vec![open(1), sent(1)];
        events.append(&mut end);
        let r = read(&trace(events));
        assert_eq!(r.transport.assessment, Assessment::Observed);
        assert_eq!(r.assessment, Assessment::Gaps);
        assert_eq!(r.gap_connection_indexes, [0]);
        let s = r.exchange_summary.unwrap();
        assert_eq!((s.status_ok, s.status_error, s.missing_status), (0, 0, 1));
        assert_eq!(s.requests[0].grpc_status, None);
        assert_eq!(s.requests[0].outcome, Outcome::MissingStatus);
        assert!(s.by_grpc_status.is_empty());
    }
}

#[test]
fn archived_linux_header_ends_remain_transport_only_regardless_of_trailer_size() {
    // Only the selected columns below came from Linux. The archive is not
    // a raw report and the peer's trailer value was never in the capture.
    let archive =
        include_str!("../docs/fixtures/gewyvern_http2_trailers_linux_x86_64_20261207.json");
    assert!(diagnose(archive).is_err());
    let saved = fixture(archive);
    let p = &saved["common_observations"];
    for case in saved["cases"].as_array().unwrap() {
        let mut raw = fixture(include_str!(
            "../docs/fixtures/http2-evidence-server-synthetic.json"
        ));
        let row = &mut raw["connections"][0];
        row["events"] = json!([
            {"type":"rst_stream","stream_id":p["server_reset"]["stream_id"],"error_code":p["server_reset"]["error_code"]},
            {"type":"end_stream","stream_id":p["server_end"]["stream_id"],"frame":p["server_end"]["frame"]}
        ]);
        row["data_accounting"] = json!({"frames":p["server_data"]["frames"],
            "data_octets":p["server_data"]["body_octets"].to_string(),
            "flow_controlled_octets":p["server_data"]["flow_controlled_octets"].to_string(),
            "padding_overhead_octets":p["server_data"]["padding_overhead_octets"].to_string()});
        row.as_object_mut()
            .unwrap()
            .remove("continued_header_blocks");
        if let Some(n) = case["cli_continued_header_blocks_field"].as_u64() {
            row["continued_header_blocks"] = json!(n);
        }
        let r = read(&raw);
        assert_eq!(r.assessment, Assessment::NoObservations);
        assert!(r.exchange_summary.is_none());
        assert_eq!(r.transport.totals.server.resets, 1);
        assert_eq!(r.transport.totals.server.end_streams, 1);
        assert_eq!(r.transport.totals.server.data.data_octets, 17);
    }
}

#[test]
fn existing_http2_sources_remain_transport_only_including_200_and_cancel() {
    macro_rules! h2 {
        ($name:literal) => {
            include_str!(concat!(
                "../docs/fixtures/http2-evidence-",
                $name,
                "-synthetic.json"
            ))
        };
    }
    for raw in [
        h2!("server"),
        h2!("resets"),
        h2!("push"),
        h2!("flow"),
        h2!("gaps"),
        h2!("connection"),
        h2!("ordered"),
        h2!("unresolved"),
    ] {
        let h = http2::diagnose(raw).unwrap();
        let r = diagnose(raw).unwrap();
        assert_eq!(r.scope, Scope::TransportOnly);
        assert_eq!(
            r.assessment,
            if h.assessment == Assessment::Gaps {
                Assessment::Gaps
            } else {
                Assessment::NoObservations
            }
        );
        assert!(r.exchange_summary.is_none());
        assert_eq!(r.gap_connection_indexes, h.gap_connection_indexes);
        assert_eq!(json!(r.transport), json!(h));
        assert!(!json!(&r).to_string().contains("grpc_status"));
    }
    let mut spoof = fixture(h2!("flow"));
    spoof["grpc_status"] = json!(0);
    spoof["exchange_summary"] = json!({"status_ok":1});
    assert_eq!(read(&spoof).scope, Scope::TransportOnly);
    assert_eq!(read(&spoof).assessment, Assessment::NoObservations);
    assert!(read(&spoof).exchange_summary.is_none());
}
