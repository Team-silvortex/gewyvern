//! Use only the explicitly retained event order from past field summaries.
//! The surrounding connection metadata is synthetic, not a recovered capture.
use super::*;

fn projected(events: Value, outcome: &str) -> Report {
    let mut v = fixture(BACKEND);
    v["connections"].as_array_mut().unwrap().truncate(1);
    v["connections"][0]["events"] = events;
    v["connections"][0]["outcome"] = json!(outcome);
    v["incomplete"] = json!(outcome != "framed");
    let report = read(&v);
    assert!(report.exchange_summary.is_none());
    report
}

fn event(token: &Value) -> Value {
    let token = token.as_str().unwrap();
    if let Some(code) = token.strip_prefix("after_first_ready:") {
        return json!({"type":"error_response","phase":"after_first_ready","sqlstate_bucket":code});
    }
    match token.strip_prefix("ready:").unwrap_or(token) {
        state @ ("I" | "T" | "E") => json!({"type":"ready","state":state}),
        name @ ("data_row" | "notification_response") => json!({"type":name}),
        _ => panic!("unexpected archived observation"),
    }
}

fn ordered(tokens: &Value) -> Report {
    projected(
        Value::Array(tokens.as_array().unwrap().iter().map(event).collect()),
        "framed",
    )
}

#[test]
fn original_transaction_startup_and_withheld_events_match_the_recorded_shapes() {
    let source =
        include_str!("../../docs/fixtures/gewyvern_postgres_cli_linux_x86_64_20261127.json");
    assert!(diagnose(source).is_err());
    let archive = fixture(source);
    for (name, row) in archive["scenarios"].as_object().unwrap() {
        let report = projected(row["events"].clone(), row["outcome"].as_str().unwrap());
        match name.as_str() {
            "copy" | "overflow" => {
                assert_eq!(report.assessment, Assessment::Gaps);
                assert_eq!(report.totals.events, 0);
            }
            "denied" => {
                assert_eq!(report.totals.before_first_ready_errors, 1);
                assert_eq!(report.totals.errors_by_sqlstate["28P01"], 1);
                assert!(report.observations[0].links.last_ready.is_none());
            }
            "transaction" => {
                assert_eq!(report.totals.errors, 3);
                assert_eq!(report.totals.transitions["E->E"], 1);
                let span = &report.observations[0].links.failed_intervals[0];
                assert_eq!(
                    (span.first_failed_ready_index, span.last_failed_ready_index),
                    (5, 7)
                );
                assert_eq!(span.left_at.unwrap().state, State::I);
                assert_eq!(span.left_at.unwrap().event_index, 8);
            }
            _ => panic!("unexpected native scenario"),
        }
    }
}

#[test]
fn repeated_failed_status_does_not_hide_a_later_independent_failure() {
    let locks = fixture(include_str!(
        "../../docs/fixtures/gewyvern_postgres_row_lock_linux_x86_64_20261207.json"
    ));
    let r = ordered(&locks["common_row_lock_report"]["events_in_order"]);
    assert_eq!(r.totals.errors_by_sqlstate["55P03"], 2);
    assert_eq!(r.totals.errors_by_sqlstate["25P02"], 1);
    let spans = &r.observations[0].links.failed_intervals;
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0].left_at.unwrap().event_index, 8);
    assert_eq!(spans[1].left_at.unwrap().event_index, 11);
    assert_eq!(r.totals.transitions["E->T"], 2);

    let cancels = fixture(include_str!(
        "../../docs/fixtures/gewyvern_postgres_cancel_linux_x86_64_20261207.json"
    ));
    let r = ordered(&cancels["common"]["updated_event_sequence"]);
    assert_eq!(r.totals.errors_by_sqlstate["57014"], 1);
    assert_eq!(r.totals.errors_by_sqlstate["other"], 1);
    assert_eq!(r.totals.failed_intervals, 1);
    assert_eq!(r.totals.transitions["E->T"], 1);
    assert_eq!(r.totals.transitions["E->E"], 1);
}

#[test]
fn notifications_do_not_create_transactions_or_explain_commit_versus_rollback() {
    let direct = fixture(include_str!(
        "../../docs/fixtures/gewyvern_postgres_notify_linux_x86_64_20261207.json"
    ));
    let deferred = fixture(include_str!(
        "../../docs/fixtures/gewyvern_postgres_deferred_notify_linux_x86_64_20261207.json"
    ));
    let r = ordered(&direct["common_fixed_notify_report"]["events_in_order"]);
    assert_eq!((r.totals.notifications, r.totals.data_rows), (3, 1));
    let r = ordered(&deferred["common_report"]["events_in_wire_order"]);
    assert_eq!((r.totals.notifications, r.totals.data_rows), (2, 3));
    assert_eq!(r.totals.transitions["T->I"], 1);

    let switches = fixture(include_str!(
        "../../docs/fixtures/gewyvern_postgres_subscription_linux_x86_64_20261207.json"
    ));
    let common = &switches["common_report"];
    let mut transitions = None;
    for case in switches["cases"].as_array().unwrap() {
        let mut seq = common["events_before_deliveries"]
            .as_array()
            .unwrap()
            .clone();
        for _ in 0..case["cli_notification_count"].as_u64().unwrap() {
            seq.push(json!("notification_response"));
        }
        seq.extend(
            common["events_after_deliveries"]
                .as_array()
                .unwrap()
                .iter()
                .cloned(),
        );
        let r = ordered(&Value::Array(seq));
        assert_eq!(r.totals.events, case["cli_event_count"]);
        assert_eq!(r.totals.notifications, case["cli_notification_count"]);
        assert_eq!(r.totals.errors, 0);
        if let Some(first) = transitions.replace(r.totals.transitions.clone()) {
            assert_eq!(first, r.totals.transitions);
        }
    }
}

#[test]
fn integrity_summaries_only_qualify_buckets_not_missing_ready_transitions() {
    let integrity = fixture(include_str!(
        "../../docs/fixtures/gewyvern_postgres_integrity_linux_x86_64_20261203.json"
    ));
    for run in integrity["runs"].as_array().unwrap() {
        let buckets = run["cases"]["integrity"]["error_buckets"]
            .as_array()
            .unwrap();
        for bucket in buckets {
            let r = projected(
                json!([
                    {"type":"ready","state":"I"},
                    {"type":"error_response","phase":"after_first_ready","sqlstate_bucket":bucket}
                ]),
                "framed",
            );
            assert_eq!(r.totals.errors_by_sqlstate[bucket.as_str().unwrap()], 1);
            assert!(r.totals.transitions.is_empty());
            assert_eq!(r.assessment, Assessment::Gaps);
        }
    }
}
