use gewyvern::evidence::Assessment;
use gewyvern::evidence::postgres::{
    Disposition, InputError, Kind, Mode, Report, State, Status, diagnose,
};
use serde_json::{Value, json};

#[path = "postgres_evidence_tdd/field.rs"]
mod field;
#[path = "postgres_evidence_tdd/flow.rs"]
mod flow;
#[path = "postgres_evidence_tdd/limits.rs"]
mod limits;
#[path = "postgres_evidence_tdd/recovery.rs"]
mod recovery;

const BACKEND: &str = include_str!("../docs/fixtures/postgres-evidence-backend-synthetic.json");
const EXTENDED: &str = include_str!("../docs/fixtures/postgres-evidence-extended-synthetic.json");
const RECOVERY: &str = include_str!("../docs/fixtures/postgres-evidence-recovery-synthetic.json");
const PENDING: &str = include_str!("../docs/fixtures/postgres-evidence-pending-synthetic.json");
const GAPS: &str = include_str!("../docs/fixtures/postgres-evidence-gaps-synthetic.json");

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn read(input: &Value) -> Report {
    diagnose(&input.to_string()).unwrap()
}

fn reject(input: &Value) {
    assert!(diagnose(&input.to_string()).is_err(), "accepted {input}");
}

fn trace(sequence: &str) -> Value {
    let events = sequence
        .split_whitespace()
        .map(|kind| match kind {
            "I" | "T" | "E" => json!({"type":"ready","state":kind}),
            "error" => json!({"type":"error_response","sqlstate_bucket":"other"}),
            _ => json!({"type":kind}),
        })
        .collect::<Vec<_>>();
    json!({"schema_version":1,"kind":"postgres_v3_exchange_trace","connections":[{"events":events}]})
}

#[test]
fn original_backend_reports_do_not_create_sync_or_statement_claims() {
    let report = diagnose(BACKEND).unwrap();
    assert_eq!(report.assessment, Assessment::Observed);
    assert!(report.exchange_summary.is_none());
    let view = json!(report);
    assert!(view.get("exchange_summary").is_none());
    assert!(view["observations"][0].get("cycles").is_none());
    let counts = report.totals;
    assert_eq!(
        (
            counts.events,
            counts.errors,
            counts.before_first_ready_errors
        ),
        (12, 3, 1)
    );
    assert_eq!((counts.data_rows, counts.notifications), (2, 1));
    assert_eq!(counts.transitions["E->E"], 1);
    assert_eq!(counts.transitions.values().sum::<usize>(), 5);
    let links = &report.observations[0].links;
    let failure = &links.errors[0];
    assert_eq!(failure.previous_ready.unwrap().state, State::T);
    assert_eq!(failure.next_ready.unwrap().state, State::E);
    let startup = &report.observations[1].links.errors[0];
    assert!(startup.previous_ready.is_none() && startup.next_ready.is_none());
    assert_eq!(startup.sqlstate_bucket, "28P01");
    assert!(report.observations.iter().all(|v| v.cycles.is_none()));
}

#[test]
fn socket_identity_not_shared_port_or_adjacency_owns_state() {
    let mut v = fixture(BACKEND);
    v["connections"][1]["local_port"] = v["connections"][0]["local_port"].clone();
    v["connections"][0]["events"]
        .as_array_mut()
        .unwrap()
        .truncate(5);
    v["connections"][1]["events"] = json!([{"type":"ready","state":"I"}]);
    let report = read(&v);
    assert_eq!(report.assessment, Assessment::Observed);
    assert_eq!(report.totals.failed_intervals, 1);
    assert_eq!(report.totals.left_failed_state, 0);
    assert!(!report.totals.transitions.contains_key("E->I"));
    assert!(
        report.observations[0].links.failed_intervals[0]
            .left_at
            .is_none()
    );
    v["connections"][1]["socket_cookie"] = v["connections"][0]["socket_cookie"].clone();
    reject(&v);
}

#[test]
fn incomplete_native_capture_does_not_invalidate_independent_observations() {
    let r = diagnose(GAPS).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1, 2]);
    assert_eq!(r.observations[0].outcome, "unsupported_type");
    assert_eq!(r.observations[1].outcome, "partial_frame");
    assert_eq!(r.totals.errors_by_sqlstate["55P03"], 1);
    assert_eq!(r.totals.data_rows, 1);
    assert_eq!(r.totals.transitions["I->I"], 1);
    assert!(r.observations[2].links.errors[0].next_ready.is_none());
    let mut v = fixture(GAPS);
    v["connections"] = json!([v["connections"][2]]);
    v["incomplete"] = json!(false);
    let r = read(&v);
    assert_eq!(r.incomplete, Some(false));
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0]);
}

#[test]
fn state_links_and_error_fields_are_derived_from_named_bounded_events_only() {
    let mut v = fixture(BACKEND);
    for code in [
        "other", "28P01", "22012", "25P02", "23502", "23503", "23505", "23514", "55P03", "57014",
    ] {
        v["connections"][0]["events"][3]["sqlstate_bucket"] = json!(code);
        assert_eq!(
            read(&v).observations[0].links.errors[0].sqlstate_bucket,
            code
        );
    }
    for (index, bad) in [
        (0, json!({"type":"ready","state":"X"})),
        (0, json!({"type":"ready","state":{"I":null}})),
        (0, json!({"type":"data_row"})),
        (1, json!({"type":"parse_complete"})),
        (1, json!({"type":"sync"})),
        (1, json!({"type":"ready","state":"T","phase":null})),
        (2, json!({"type":"data_row","value":"private"})),
        (2, json!({"type":{"data_row":null}})),
        (2, json!(["data_row"])),
        (
            3,
            json!({"type":"error_response","phase":"before_first_ready","sqlstate_bucket":"22012"}),
        ),
        (
            3,
            json!({"type":"error_response","sqlstate_bucket":"22012"}),
        ),
        (
            3,
            json!({"type":"error_response","phase":"after_first_ready","sqlstate_bucket":"ZZZZZ"}),
        ),
    ] {
        let mut v = fixture(BACKEND);
        v["connections"][0]["events"][index] = bad;
        reject(&v);
    }
}
