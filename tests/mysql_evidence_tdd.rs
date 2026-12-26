use gewyvern::evidence::Assessment;
use gewyvern::evidence::mysql::{
    Awaiting, Format, InputError, MAX_REPORT_BYTES, Outcome, Phase, Report, Request, Terminator,
    diagnose,
};
use serde_json::{Value, json};

#[path = "mysql_evidence_tdd/field.rs"]
mod field;
#[path = "mysql_evidence_tdd/flow.rs"]
mod flow;
#[path = "mysql_evidence_tdd/limits.rs"]
mod limits;
#[path = "mysql_evidence_tdd/recovery.rs"]
mod recovery;

const BACKEND: &str = include_str!("../docs/fixtures/mysql-evidence-backend-synthetic.json");
const PREPARED: &str = include_str!("../docs/fixtures/mysql-evidence-prepared-synthetic.json");
const MULTIPLE: &str = include_str!("../docs/fixtures/mysql-evidence-multiple-synthetic.json");
const RECOVERY: &str = include_str!("../docs/fixtures/mysql-evidence-recovery-synthetic.json");
const PENDING: &str = include_str!("../docs/fixtures/mysql-evidence-pending-synthetic.json");
const GAPS: &str = include_str!("../docs/fixtures/mysql-evidence-gaps-synthetic.json");

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn read(input: &Value) -> Report {
    diagnose(&input.to_string()).unwrap()
}

fn reject(input: &Value) {
    assert!(diagnose(&input.to_string()).is_err(), "accepted {input}");
}

fn trace(deprecate_eof: bool, events: Value) -> Value {
    json!({"schema_version":1,"kind":"mysql_classic_exchange_trace",
        "connections":[{"deprecate_eof":deprecate_eof,"events":events}]})
}

#[test]
fn native_replies_have_no_request_or_status_claims_and_preserve_null() {
    let r = diagnose(BACKEND).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.source_kind, "mysql_classic_single_column");
    assert_eq!(r.remote_tcp_port, Some(3306));
    assert_eq!(r.scope_sha256.as_ref().unwrap().len(), 64);
    assert_eq!(r.by_outcome["framed"], 2);
    let b = r.totals.backend.as_ref().unwrap();
    assert_eq!((r.totals.events, b.auth_ok), (13, 1));
    assert_eq!((r.totals.rows, b.null_rows, b.empty_rows), (4, 1, 1));
    assert_eq!((r.totals.result_sets, r.totals.command_ok), (2, 1));
    assert_eq!(r.totals.errors_by_sqlstate["28000"], 2);
    assert_eq!(b.authentication_errors, 1);
    assert_eq!(r.totals.errors_with_later_success, 2);
    assert!(r.exchange_summary.is_none());
    for (i, row) in r.observations.iter().enumerate() {
        assert!(row.exchange.is_none());
        assert!(row.links.last_observed_status.is_none());
        assert_eq!(
            json!(row.events),
            fixture(BACKEND)["connections"][i]["events"]
        );
        for e in &row.links.errors {
            assert_eq!(e.position, None);
            assert!(e.previous_status.is_none() && e.next_status.is_none());
        }
    }
    let command = &r.observations[0].links.errors[1];
    let auth = &r.observations[1].links.errors[0];
    assert_eq!((auth.errno, command.errno), (1045, 1045));
    assert_eq!(
        (auth.phase, command.phase),
        (Phase::Authentication, Phase::Command)
    );
    assert_eq!(
        (auth.next_success_index, command.next_success_index),
        (None, Some(9))
    );
}

#[test]
fn row_phase_errors_terminate_without_manufacturing_a_complete_set() {
    let mut v = fixture(BACKEND);
    let e = v["connections"][0]["events"].as_array_mut().unwrap();
    e.remove(5);
    let r = read(&v);
    assert_eq!((r.totals.result_sets, r.totals.rows), (1, 4));
    assert_eq!(
        r.observations[0].links.errors[0].next_success_index,
        Some(8)
    );
    v["connections"][0]["events"][5] = json!({"type":"command_ok"});
    reject(&v);
}

#[test]
fn missing_mandatory_fields_wrong_phases_and_embedded_values_are_rejected() {
    for (i, event) in [
        (0, json!({"type":0})),
        (0, json!({"type":{"greeting_v10":null}})),
        (0, json!({"type":"greeting_v10","version":"private"})),
        (0, json!({"type":"auth_ok"})),
        (1, json!({"type":"greeting_v10"})),
        (
            1,
            json!({"type":"error","phase":"authentication","errno":1045,"sqlstate_bucket":"28000"}),
        ),
        (2, json!({"type":"row"})),
        (2, json!({"type":"row","value_bytes":2097149})),
        (2, json!({"type":"row","value_bytes":0,"value":"private"})),
        (2, json!({"type":"stmt_prepare"})),
        (2, json!(["command_ok"])),
        (4, json!({"type":"command_ok"})),
        (
            6,
            json!({"type":"error","phase":"authentication","errno":1045,"sqlstate_bucket":"28000"}),
        ),
        (
            6,
            json!({"type":"error","phase":"command","errno":0,"sqlstate_bucket":"other"}),
        ),
        (
            6,
            json!({"type":"error","phase":"command","errno":1,"sqlstate_bucket":"ZZZZZ"}),
        ),
        (
            6,
            json!({"type":"error","phase":"command","errno":1,"sqlstate_bucket":"other","status_flags":2}),
        ),
        (10, json!({"type":"row","value_bytes":null})),
    ] {
        let mut v = fixture(BACKEND);
        v["connections"][0]["events"][i] = event;
        reject(&v);
    }
    let mut v = fixture(BACKEND);
    v["connections"][0]["events"][2]["value_bytes"] = json!(2097148);
    assert_eq!(read(&v).totals.backend.unwrap().null_rows, 0);
    for stop in [0, 1, 3, 4, 5, 9] {
        let mut v = fixture(BACKEND);
        v["connections"][0]["events"]
            .as_array_mut()
            .unwrap()
            .truncate(stop);
        reject(&v);
    }
}

#[test]
fn zero_payload_greeting_is_a_gap_not_a_framed_socket() {
    let r = diagnose(GAPS).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    assert_eq!(r.totals.events, 3);
    assert_eq!(r.observations[1].server_payload_segments, Some(0));
    assert_eq!(r.observations[1].outcome, "partial_frame");
    assert_eq!(r.observations[2].links.errors[0].next_success_index, None);
    assert_eq!(r.counters.unwrap().unanchored_payload_packets, 1);
    let mut v = fixture(GAPS);
    v["connections"][1]["outcome"] = json!("unsupported_type");
    reject(&v);
}
