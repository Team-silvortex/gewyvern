use gewyvern::evidence::Assessment;
use gewyvern::evidence::memcached::{InputError, MAX_REPORT_BYTES, Report, State, diagnose};
use serde_json::{Value, json};

#[path = "memcached_evidence_tdd/associations.rs"]
mod associations;
#[path = "memcached_evidence_tdd/field.rs"]
mod field;
#[path = "memcached_evidence_tdd/limits.rs"]
mod limits;

const BACKEND: &str = include_str!("../docs/fixtures/memcached-evidence-backend-synthetic.json");
const PIPELINE: &str = include_str!("../docs/fixtures/memcached-evidence-pipeline-synthetic.json");
const REUSE: &str = include_str!("../docs/fixtures/memcached-evidence-reuse-synthetic.json");
const UNRESOLVED: &str =
    include_str!("../docs/fixtures/memcached-evidence-unresolved-synthetic.json");
const GAPS: &str = include_str!("../docs/fixtures/memcached-evidence-gaps-synthetic.json");

fn fixture(input: &str) -> Value {
    serde_json::from_str(input).unwrap()
}

fn trace(events: Value) -> Value {
    json!({"schema_version":1,"kind":"memcached_binary_exchange_trace","connections":[{"events":events}]})
}

fn read(input: &Value) -> Report {
    diagnose(&input.to_string()).unwrap()
}

fn reject(input: &Value) {
    assert!(
        diagnose(&input.to_string()).is_err(),
        "unexpected acceptance"
    );
}

#[test]
fn replies_do_not_establish_request_order_or_silence() {
    let r = diagnose(BACKEND).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!((r.connections, r.totals.replies), (2, 10));
    assert!(r.exchange_summary.is_none());
    assert_eq!(
        (r.totals.hits, r.totals.empty_hits, r.totals.hit_value_bytes),
        (2, 1, 5)
    );
    assert_eq!((r.totals.misses, r.totals.stat_entries), (1, 2));
    assert_eq!(
        (
            r.totals.quiet_replies,
            r.totals.quiet_errors,
            r.totals.errors
        ),
        (6, 4, 4)
    );
    assert_eq!(
        json!(r.totals.errors_by_status),
        json!({"1":1,"2":1,"6":1,"4660":1})
    );
    assert_eq!(r.observations[0].max_replies_per_segment, Some(8));
    assert!(r.observations[1].replies.is_empty());
    for row in &r.observations {
        assert!(row.exchange.is_none());
        assert!(row.replies.iter().all(|v| v.request_index.is_none()));
    }
    let events = &r.observations[0].replies;
    assert_eq!(events[0].reply.value_bytes, Some(0));
    assert_eq!(events[2].reply.result, "not_found");
    assert_eq!(events[3].reply.key_bytes, Some(3));
    assert_eq!(events[4].reply.result, "miss");
    assert_eq!(events[4].reply.value_bytes, None);
    assert_eq!(events[6].reply.entries, Some(2));
    assert_eq!(events[7].reply.result, "non_numeric");
    assert_eq!(events[8].reply.result, "error");
    assert_eq!(events[8].next_success_index, Some(9));
}

#[test]
fn only_later_zero_status_in_the_same_connection_can_follow_an_error() {
    let mut v = fixture(REUSE);
    v["connections"][0]["events"] = json!([
        {"type":"request","operation":"addq","tag":1},
        {"type":"reply","operation":"addq","tag":1,"status":2},
        {"type":"request","operation":"getq","tag":2},
        {"type":"reply","operation":"getq","tag":2,"status":1}
    ]);
    let r = read(&v);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!((r.totals.errors, r.totals.misses), (1, 1));
    assert_eq!(r.totals.errors_with_later_success, 0);
    assert_eq!(r.observations[0].replies[0].next_success_index, None);
}

#[test]
fn empty_connections_and_gaps_are_different_from_fully_observed_errors() {
    let r = diagnose(GAPS).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    assert_eq!(r.counters.unwrap().unanchored_payload_packets, 1);
    assert_eq!((r.totals.replies, r.totals.misses), (1, 1));
    let mut v = fixture(BACKEND);
    v["connections"].as_array_mut().unwrap().remove(0);
    assert_eq!(read(&v).assessment, Assessment::NoObservations);
    v["connections"] = json!([]);
    assert_eq!(read(&v).assessment, Assessment::NoObservations);
    v["counters"]["missing_cookie"] = json!(1);
    assert_eq!(
        diagnose(&v.to_string()).unwrap_err(),
        InputError::InconsistentCoverage
    );
    v["incomplete"] = json!(true);
    assert_eq!(read(&v).assessment, Assessment::Gaps);
    assert_eq!(
        read(&trace(json!([]))).assessment,
        Assessment::NoObservations
    );
    let r = read(&trace(json!([
        {"type":"request","operation":"quitq","tag":0},
        {"type":"reply","operation":"quitq","tag":0,"status":65535}
    ])));
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!((r.totals.replies, r.totals.quiet_errors), (1, 1));
}
