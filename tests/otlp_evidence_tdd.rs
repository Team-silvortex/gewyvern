use gewyvern::evidence::otlp::{
    Delivery, InputError, Issue, Items, MAX_REPORT_BYTES, Outcome, Report, Scope, Signal,
    Transport, diagnose,
};
use gewyvern::evidence::{Assessment, grpc, http, http2};
use serde_json::{Value, json};

#[path = "otlp_evidence_tdd/association.rs"]
mod association;
#[path = "otlp_evidence_tdd/limits.rs"]
mod limits;
#[path = "otlp_evidence_tdd/windows.rs"]
mod windows;

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!("../docs/fixtures/", $name, "-synthetic.json"))
    };
}

const HTTP: &str = sample!("otlp-evidence-http");
const ROLLING: &str = sample!("otlp-evidence-http-gaps");
const HTTP2: &str = sample!("otlp-evidence-http2");
const GRPC: &str = sample!("otlp-evidence-grpc");
const GAPS: &str = sample!("otlp-evidence-grpc-gaps");

fn fixture(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn read(value: &Value) -> Report {
    diagnose(&value.to_string()).unwrap()
}

fn invalid(value: &Value) {
    assert!(
        diagnose(&value.to_string()).is_err(),
        "unexpectedly accepted input"
    );
}

fn single_http(status: u16) -> Value {
    let mut doc = fixture(HTTP);
    let row = &mut doc["source"]["connections"][0];
    row["transactions"].as_array_mut().unwrap().truncate(1);
    row["transactions"][0]["status"] = json!(status);
    doc["source"]["connections"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    doc["requests"] = json!([doc["requests"][5]]);
    doc["responses"] = json!([doc["responses"][2]]);
    doc
}

#[test]
fn six_exports_are_not_six_successes_or_the_number_of_http_200s() {
    let r = diagnose(HTTP).unwrap();
    assert_eq!((r.kind, r.schema_version), ("otlp_evidence", 1));
    assert_eq!(r.source_kind, "otlp_exchange_trace");
    assert_eq!(r.scope, Scope::OtlpExchange);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.connections, 2);
    let Transport::Http(h) = &r.transport else {
        unreachable!()
    };
    assert_eq!((h.interim_responses, h.final_responses), (2, 7));
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.requests.len(), s.http_200, s.transport_success),
        (6, 4, 4)
    );
    assert_eq!(
        (
            s.full_success,
            s.warning_only,
            s.partial_rejection,
            s.all_rejected,
            s.failure,
            s.unknown
        ),
        (2, 1, 1, 1, 2, 0)
    );
    assert_eq!(s.transport_success_with_rejections, [0, 3]);
    for (i, marker, tx, status, outcome, accepted, rejected) in [
        (0, 5, 0, 200, Outcome::PartialRejection, Some(3), Some(2)),
        (1, 1, 2, 200, Outcome::FullSuccess, Some(100), Some(0)),
        (2, 3, 3, 503, Outcome::Failure, None, None),
        (3, 2, 4, 200, Outcome::AllRejected, Some(0), Some(3)),
        (4, 4, 0, 200, Outcome::FullSuccess, Some(24), Some(0)),
        (5, 0, 1, 400, Outcome::Failure, None, None),
    ] {
        let export = &s.requests[i];
        assert_eq!(export.request_marker_index, marker);
        assert_eq!(export.link.transaction_index, Some(tx));
        assert_eq!(export.link.http_status, Some(status));
        assert_eq!(export.outcome, outcome);
        assert_eq!(export.accepted_items, accepted.map(Items));
        assert_eq!(export.rejected_items, rejected.map(Items));
    }
    let traces = &s.by_signal[&Signal::Traces];
    assert_eq!(
        (
            traces.known_sent_items,
            traces.known_accepted_items,
            traces.known_rejected_items
        ),
        (Items(8), Items(3), Items(5))
    );
    let logs = &s.by_signal[&Signal::Logs];
    assert_eq!(
        (logs.unknown_rejected_counts, logs.unknown_accepted_counts),
        (2, 2)
    );
    assert_eq!(logs.known_accepted_items, Items(24));
    assert_eq!(s.by_signal[&Signal::Metrics].known_rejected_items, Items(0));
}

#[test]
fn an_explicit_empty_success_zero_warning_and_missing_response_are_different() {
    for (partial, warning) in [
        (None, false),
        (Some(json!({})), false),
        (Some(json!({"rejected_spans":"0"})), false),
        (Some(json!({"message_present":true})), true),
        (
            Some(json!({"rejected_spans":0,"message_present":true})),
            true,
        ),
    ] {
        let mut doc = single_http(200);
        let reply = doc["responses"][0].as_object_mut().unwrap();
        reply.remove("partial_success");
        if let Some(value) = partial.clone() {
            reply.insert("partial_success".into(), value);
        }
        let r = read(&doc);
        assert_eq!(r.assessment, Assessment::Observed);
        let s = r.exchange_summary.unwrap();
        assert_eq!(s.full_success, 1);
        assert_eq!(s.warning_only, usize::from(warning));
        assert_eq!(s.requests[0].accepted_items, Some(Items(5)));
        let ack = s.requests[0].response.as_ref().unwrap();
        assert_eq!(
            (ack.partial_success_present, ack.warning_only),
            (partial.is_some(), warning)
        );
    }
    let mut doc = single_http(200);
    doc["responses"] = json!([]);
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.transport_success, s.unknown, s.full_success), (1, 1, 0));
    assert_eq!(s.requests[0].issue, Some(Issue::MissingResponse));
    assert_eq!(s.requests[0].rejected_items, None);
}

#[test]
fn failed_calls_are_not_a_measurement_of_data_loss_and_other_2xx_are_not_otlp_acks() {
    for status in [
        200, 201, 202, 204, 301, 304, 400, 401, 404, 408, 429, 500, 502, 503, 504, 599,
    ] {
        let mut doc = single_http(status);
        doc["responses"] = json!([]);
        let r = read(&doc);
        let s = r.exchange_summary.unwrap();
        let exp = &s.requests[0];
        assert_eq!(
            exp.link.delivery,
            match status {
                200 => Delivery::Success,
                400.. => Delivery::HttpError,
                _ => Delivery::UnexpectedStatus,
            }
        );
        assert_eq!(
            exp.outcome,
            if status >= 400 {
                Outcome::Failure
            } else {
                Outcome::Unknown
            }
        );
        assert_eq!(r.assessment == Assessment::Observed, status >= 400);
        assert!(exp.accepted_items.is_none() && exp.rejected_items.is_none());
        if status != 200 {
            let r = read(&single_http(status));
            assert_eq!(r.assessment, Assessment::Gaps);
            let s = r.exchange_summary.unwrap();
            assert_eq!(s.unlinked[0].issue, Issue::UnexpectedResponse);
            assert_eq!(s.requests[0].rejected_items, None);
        }
    }
}

#[test]
fn counts_are_per_signal_exact_and_do_not_assume_the_request_size() {
    for (sent, rejected, outcome, accepted) in [
        (Some(0), 0, Outcome::FullSuccess, Some(0)),
        (Some(5), 0, Outcome::FullSuccess, Some(5)),
        (Some(5), 2, Outcome::PartialRejection, Some(3)),
        (Some(5), 5, Outcome::AllRejected, Some(0)),
        (None, 0, Outcome::FullSuccess, None),
        (None, 2, Outcome::RejectionsObserved, None),
    ] {
        let mut doc = single_http(200);
        if let Some(n) = sent {
            doc["requests"][0]["sent_items"] = json!(n);
        } else {
            doc["requests"][0]
                .as_object_mut()
                .unwrap()
                .remove("sent_items");
        }
        doc["responses"][0]["partial_success"] = json!({"rejected_spans":rejected});
        let r = read(&doc);
        assert_eq!(
            r.assessment == Assessment::Gaps,
            outcome == Outcome::RejectionsObserved
        );
        let s = r.exchange_summary.unwrap();
        assert_eq!(s.requests[0].outcome, outcome);
        assert_eq!(s.requests[0].accepted_items, accepted.map(Items));
        assert_eq!(s.requests[0].rejected_items, Some(Items(rejected)));
        assert_eq!(
            s.by_signal[&Signal::Traces].unknown_sent_counts,
            usize::from(sent.is_none())
        );
    }
}

#[test]
fn unannotated_sources_preserve_the_exact_transport_report_but_supply_no_export() {
    for (raw, expected) in [
        (HTTP, "http_evidence"),
        (HTTP2, "http2_evidence"),
        (GRPC, "grpc_evidence"),
        (GAPS, "grpc_evidence"),
    ] {
        let source = fixture(raw)["source"].to_string();
        let plain = diagnose(&source).unwrap();
        assert_eq!(plain.scope, Scope::TransportOnly);
        assert_ne!(plain.assessment, Assessment::Observed);
        assert!(plain.exchange_summary.is_none());
        let original = match expected {
            "http_evidence" => json!(http::diagnose(&source).unwrap()),
            "http2_evidence" => json!(http2::diagnose(&source).unwrap()),
            _ => json!(grpc::diagnose(&source).unwrap()),
        };
        assert_eq!(json!(plain.transport), original);
        assert_eq!(json!(diagnose(raw).unwrap().transport), original);
    }
}
