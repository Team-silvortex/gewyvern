use super::{
    BoundCause, BoundInput, Decision, Fact, Policy, Relation, SOURCE, Stage, State, compiled,
};
use crate::{Frame, diagnose, diagnose_with};

const CAPTURE: &str =
    include_str!("../../../../docs/fixtures/mqtt-evidence-backend-synthetic.json");
const RESUME: &str = include_str!("../../../../docs/fixtures/mqtt-evidence-resume-synthetic.json");
const DUPLEX: &str = include_str!("../../../../docs/fixtures/mqtt-evidence-duplex-synthetic.json");
const RESET: &str = include_str!("../../../../docs/fixtures/mqtt-evidence-reset-synthetic.json");

fn changed(old: &str, new: &str) -> Policy {
    assert_eq!(SOURCE.matches(old).count(), 1, "{old}");
    Policy::compile(&SOURCE.replace(old, new)).unwrap()
}

#[test]
fn capture_and_trace_share_frame_bindings_not_session_evidence() {
    let policy = changed("count: :pubrec", "count: :puback");
    for input in [CAPTURE, DUPLEX] {
        let before = diagnose(input).unwrap();
        let after = diagnose_with(input, &policy).unwrap();
        assert_eq!(
            after.totals.puback,
            before.totals.puback + before.totals.pubrec
        );
        assert_eq!(after.totals.pubrec, 0);
        assert_eq!(after.totals.frames, before.totals.frames);
        assert_eq!(
            serde_json::to_value(&before.observations).unwrap(),
            serde_json::to_value(&after.observations).unwrap()
        );
        assert_eq!(after.exchange_summary.is_none(), input == CAPTURE);
    }
    let redirect = changed("count: :accepted", "count: :refused");
    let report = diagnose_with(CAPTURE, &redirect).unwrap();
    assert_eq!((report.totals.accepted, report.totals.refused), (0, 3));
    assert_eq!(report.totals.refusals_by_code.len(), 1);
}

impl Policy {
    // Instrument the same route expansion without adding hooks to the live selector.
    gewyvern_evidence::machine::policy!(@bind
        fn probe(&self, stage: Stage, value: impl FnOnce() -> Option<u64>, state: Option<State>, read: impl Fn(Fact) -> bool)
            => (stage, value(), state) or Control { fact => read(fact) }
    );
}

#[test]
fn bound_inputs_are_read_once_and_only_reached_guards_extract_facts() {
    use std::cell::{Cell, RefCell};
    for policy in [compiled(), &Policy::compile(SOURCE).unwrap()] {
        let run = |stage, qos, state, dup| {
            let values = Cell::new(0);
            let reads = RefCell::new(Vec::new());
            let decision = policy.probe(
                stage,
                || {
                    values.set(values.get() + 1);
                    qos
                },
                state,
                |fact| {
                    reads.borrow_mut().push(fact);
                    fact != Fact::Duplicate || dup
                },
            );
            assert_eq!(values.get(), 1);
            (decision.relation, reads.into_inner())
        };
        let prior = Some(State::AwaitPubrec);
        assert_eq!(
            run(Stage::Publish, Some(0), prior, true),
            (Some(Relation::NoAckRequired), vec![])
        );
        assert_eq!(
            run(Stage::Publish, Some(2), prior, false),
            (Some(Relation::Ambiguous), vec![Fact::Duplicate])
        );
        assert_eq!(
            run(Stage::Publish, Some(2), prior, true),
            (
                Some(Relation::PublishRetry),
                vec![Fact::Duplicate, Fact::Same]
            )
        );
        assert_eq!(
            run(Stage::Puback, None, prior, true),
            (Some(Relation::WrongStage), vec![])
        );
    }
}

#[test]
fn matched_default_is_not_a_miss_and_does_not_trigger_control() {
    let policy = changed(
        ":puback, :state.await_puback, next: :complete, flow: :complete, relation: :completed, bind: :release",
        ":puback, :state.await_puback, flow: :none",
    );
    assert!(policy.control(Stage::Puback, Some(State::AwaitPuback)) == Decision::default());
    assert_eq!(
        policy.control(Stage::Puback, None).relation,
        Some(Relation::Unmatched)
    );
}

#[test]
fn a_policy_can_reclassify_qos_zero_but_cannot_supply_a_missing_packet_id() {
    let policy = changed(
        ":publish, 0, relation: :no_ack_required",
        ":publish, 0, next: :await_puback, flow: :begin, relation: :started, gap: :mark",
    );
    let before = diagnose(DUPLEX).unwrap();
    let after = diagnose_with(DUPLEX, &policy).unwrap();
    let event = after.observations[0].events.last().unwrap();
    assert_eq!(event.relation, Some(Relation::Started));
    assert_eq!(event.transaction_index, None);
    assert_eq!(after.gap_connection_indexes, [0]);
    assert_eq!(
        serde_json::to_value(after.exchange_summary).unwrap(),
        serde_json::to_value(before.exchange_summary).unwrap()
    );
}

#[test]
fn a_missing_completion_rule_leaves_the_original_transaction_pending() {
    let policy = changed(
        ":pubcomp, :state.await_pubcomp,",
        ":pubcomp, :state.await_puback,",
    );
    let report = diagnose_with(RESUME, &policy).unwrap();
    let summary = report.exchange_summary.unwrap();
    assert_eq!(report.totals.pubcomp, 1);
    assert_eq!(summary.completed_qos1, 1);
    assert_eq!((summary.completed_qos2, summary.pending), (0, 1));
    assert_eq!(summary.completed_across_connections, 0);
    assert_eq!(summary.transactions[1].state, State::AwaitPubcomp);
    assert!(summary.transactions[1].completed_at.is_none());
    let event = &report.observations[2].events[2];
    assert_eq!(event.relation, Some(Relation::WrongStage));
    assert_eq!(event.transaction_index, None);
    assert_eq!(report.gap_connection_indexes, [0, 2]);
}

#[test]
fn retry_and_resume_guards_use_only_witnessed_metadata() {
    let policy = changed(
        ":publish, :state.await_pubrec, :duplicate, :same,",
        ":publish, :state.await_pubcomp, :duplicate, :same,",
    );
    let report = diagnose_with(RESUME, &policy).unwrap();
    let summary = report.exchange_summary.unwrap();
    assert_eq!(summary.publish_retries, 0);
    assert_eq!(summary.ambiguous, 1);
    assert_eq!(summary.transactions[1].state, State::Ambiguous);
    assert_eq!(report.observations[1].events[1].transaction_index, None);

    let policy = changed(
        ":session, 1, :previous,",
        ":session, 1, :previous, :duplicate,",
    );
    let report = diagnose_with(RESUME, &policy).unwrap();
    let summary = report.exchange_summary.unwrap();
    assert_eq!(
        (summary.linked_resumptions, summary.unlinked_resumptions),
        (0, 2)
    );
    assert_eq!(summary.transactions[1].state, State::SessionReset);
    assert_eq!(summary.transactions[1].reset_at_connection_index, Some(1));
    assert_eq!(report.observations[1].resumed_from_connection_index, None);
}

#[test]
fn summary_selects_by_state_and_qos_without_changing_event_links() {
    let policy = changed(
        "tally: :completed_qos2",
        "tally: :completed_qos1, gap: :mark",
    );
    let report = diagnose_with(DUPLEX, &policy).unwrap();
    let summary = report.exchange_summary.unwrap();
    assert_eq!((summary.completed_qos1, summary.completed_qos2), (3, 0));
    assert_eq!(summary.repeated_pubrec, 1);
    assert_eq!(summary.transactions[2].pubrec.unwrap().event_index, 8);
    assert_eq!(report.gap_connection_indexes, [0]);
    assert_eq!(summary.transactions[2].state, State::Complete);

    let policy = changed("tally: :reset, gap: :mark", "tally: :pending");
    let report = diagnose_with(RESET, &policy).unwrap();
    let summary = report.exchange_summary.unwrap();
    assert_eq!((summary.reset, summary.pending), (0, 1));
    assert_eq!(summary.transactions[0].state, State::SessionReset);
    assert_eq!(report.gap_connection_indexes, [1]);
}

#[test]
fn invalid_destinations_and_internal_events_are_closed_at_the_boundary() {
    for (key, invalid) in [
        ("count: :puback", "count: :unknown"),
        ("count: :puback", "count: :frames"),
        ("count: :puback", "count: :publish_payload_bytes"),
        ("count: :accepted", "count: :refusals_by_code"),
        ("count: :pubrec", "count: :completed_qos1"),
        ("tally: :pending", "tally: :transactions"),
        ("tally: :pending", "tally: :completed_across_connections"),
        ("tally: :pending", "tally: :pubrec"),
        ("tally: :reset", "tally: :typo"),
        ("gap: :mark", "gap: :unknown"),
        ("flow: :begin", "flow: :invalid"),
        ("scope: :session_peer", "scope: :session"),
        ("bind: :release", "bind: :complete"),
        ("relation: :progress", "relation: :invalid"),
        ("next: :complete", "next: :unknown"),
        (":summary, 1,", ":summary, 1, :same,"),
        (":summary, tally: :pending", ":summary, next: :complete"),
    ] {
        assert!(SOURCE.contains(key));
        assert!(
            Policy::compile(&SOURCE.replace(key, invalid)).is_err(),
            "{invalid}"
        );
    }
    for tag in [
        "finish", "summary", "control", "session", "command", "scope", "bind",
    ] {
        assert!(serde_json::from_value::<Frame>(serde_json::json!({"type":tag})).is_err());
    }
}

#[test]
fn missing_resume_effect_cannot_attach_an_earlier_session() {
    let policy = changed("flow: :link, relation: :resumed", "relation: :resumed");
    assert!(diagnose_with(RESUME, &policy).is_err());
    assert!(diagnose(RESUME).is_ok());
}

#[test]
fn both_json_paths_require_string_tags_and_consume_exactly_one_shape() {
    use crate::Side;
    use serde_json::{from_str, from_value, json, to_value};

    for bad in [
        json!(0),
        json!(1),
        json!(["broker"]),
        json!({"client":null}),
    ] {
        assert!(from_str::<Side>(&bad.to_string()).is_err(), "{bad}");
        assert!(from_value::<Side>(bad.clone()).is_err(), "{bad}");
    }
    for bad in [
        json!({"type":8}),
        json!({"type":{"pingresp":null}}),
        json!({"type":"pingresp","packet_id":null}),
        json!({"type":"pubrec","packet_id":null}),
        json!({"type":"pubrec","packet_id":1,"codes":[0]}),
        json!({"type":"suback","packet_id":1,"codes":[0,1,2,0,1,2,0,1,2]}),
        json!({"type":"publish","qos":0,"dup":false,"retain":false,"payload_bytes":1}),
        json!(["pingresp"]),
    ] {
        assert!(from_str::<Frame>(&bad.to_string()).is_err(), "{bad}");
        assert!(from_value::<Frame>(bad.clone()).is_err(), "{bad}");
    }
    for row in serde_json::from_str::<serde_json::Value>(CAPTURE).unwrap()["connections"]
        .as_array()
        .unwrap()
    {
        for input in row["events"].as_array().unwrap() {
            let frame = from_value::<Frame>(input.clone()).unwrap();
            assert_eq!(to_value(frame).unwrap(), *input);
        }
    }
    assert!(from_str::<Frame>(r#"{"packet_id":7,"type":"pubrec","packet_id":7}"#).is_err());
    assert!(from_str::<Frame>(r#"{"type":"pingresp","type":"pingresp"}"#).is_err());
}

#[test]
fn generated_counters_are_one_to_one_and_ordered() {
    use crate::oracle::bank;
    bank(SOURCE, "count", super::Counts::apply);
    bank(SOURCE, "tally", super::ExchangeSummary::apply);
}

#[test]
fn reset_invalidates_the_binding_even_if_the_finish_rule_leaves_state_unchanged() {
    let policy = changed(
        ":finish, :unless.ambiguous, next: :session_reset",
        ":finish, :unless.ambiguous, flow: :none",
    );
    let report = diagnose_with(RESET, &policy).unwrap();
    let events = &report.observations[1].events;
    assert_eq!(events[1].relation, Some(Relation::Unmatched));
    assert_eq!(events[1].transaction_index, None);
    assert_eq!(events[2].transaction_index, Some(1));
    assert_eq!(events[3].transaction_index, Some(1));
    let s = report.exchange_summary.unwrap();
    assert_eq!(
        (s.pending, s.reset, s.completed_qos1, s.completed_qos2),
        (1, 0, 1, 0)
    );
    assert_eq!(s.transactions[0].state, State::AwaitPubcomp);
    assert_eq!(s.transactions[0].reset_at_connection_index, None);
    assert!(s.transactions[0].completed_at.is_none());
}

#[test]
fn packet_scope_is_selected_before_looking_up_a_duplex_id() {
    let policy = changed(
        "count: :puback, scope: :session_peer",
        "count: :puback, scope: :session_sender",
    );
    let normal = diagnose(DUPLEX).unwrap();
    let changed = diagnose_with(DUPLEX, &policy).unwrap();
    assert_eq!(normal.observations[0].events[4].transaction_index, Some(0));
    let ack = &changed.observations[0].events[4];
    assert_eq!(ack.transaction_index, None);
    assert_eq!(ack.relation, Some(Relation::WrongStage));
    assert_eq!(normal.totals.puback, changed.totals.puback);
    assert_eq!(changed.observations[0].events[5].transaction_index, Some(1));
}

#[test]
fn collision_can_release_its_id_without_claiming_a_completion() {
    let mut trace: serde_json::Value = serde_json::from_str(DUPLEX).unwrap();
    let events = &mut trace["connections"][0]["events"];
    *events = serde_json::json!([events[0], events[1], events[1], events[1], events[4]]);
    let policy = changed(
        "next: :ambiguous, relation: :ambiguous",
        "next: :ambiguous, bind: :release, relation: :ambiguous",
    );
    let text = trace.to_string();
    for (rules, expected) in [(compiled(), None), (&policy, Some(1))] {
        let report = diagnose_with(&text, rules).unwrap();
        let row = &report.observations[0].events;
        let s = report.exchange_summary.unwrap();
        assert_eq!(s.transactions[0].state, State::Ambiguous);
        assert!(s.transactions[0].completed_at.is_none());
        assert_eq!(row[2].transaction_index, None);
        assert_eq!(row[4].transaction_index, expected);
        assert_eq!(s.completed_qos1, usize::from(expected.is_some()));
    }
}

#[test]
fn held_completion_survives_reuse_and_session_reset() {
    use serde_json::{Value, json};
    let held = changed(
        ":puback, :state.await_puback, next: :complete, flow: :complete, relation: :completed, bind: :release",
        ":puback, :state.await_puback, next: :complete, flow: :complete, relation: :completed, bind: :keep",
    );
    let mut trace: Value = serde_json::from_str(DUPLEX).unwrap();
    let mut start = trace["connections"][0].clone();
    let e = &trace["connections"][0]["events"];
    start["events"] = json!([e[0], e[1], e[4], e[1], e[4]]);
    let mut restart = start.clone();
    restart["events"] = json!([e[0], e[1], e[4]]);
    trace["connections"] = json!([start, restart]);
    let text = trace.to_string();
    let report = diagnose_with(&text, &held).unwrap();
    let s = report.exchange_summary.unwrap();
    assert_eq!((s.completed_qos1, s.reset, s.transactions.len()), (2, 0, 2));
    assert_eq!(s.transactions[0].completed_at.unwrap().event_index, 2);
    assert_eq!(s.transactions[0].reset_at_connection_index, None);
    assert_eq!(report.observations[0].events[4].transaction_index, None);
    assert_eq!(report.observations[1].events[2].transaction_index, Some(1));
    assert_eq!(
        diagnose(&text)
            .unwrap()
            .exchange_summary
            .unwrap()
            .completed_qos1,
        3
    );
}

#[test]
fn selecting_an_index_never_rewrites_observed_publishers() {
    let changed_scope = changed(
        "on :publish, :command, scope: :session_sender",
        "on :publish, :command, scope: :session_peer",
    );
    let report = diagnose_with(DUPLEX, &changed_scope).unwrap();
    let tx = report.exchange_summary.unwrap().transactions;
    assert!(!tx.is_empty());
    for t in tx {
        let event = &report.observations[t.publish.connection_index].events[t.publish.event_index];
        assert_eq!(t.publisher, event.from);
    }

    let missing = changed("count: :puback, scope: :session_peer", "count: :puback");
    assert!(diagnose_with(DUPLEX, &missing).is_err());
    assert!(
        diagnose_with(CAPTURE, &missing)
            .unwrap()
            .exchange_summary
            .is_none()
    );
}

#[test]
fn a_connection_can_decline_continuity_without_losing_its_own_ack() {
    let local = changed(
        "on :session, 0, flow: :reset, bind: :keep",
        "on :session, 0, flow: :reset, bind: :release",
    );
    let report = diagnose_with(RESUME, &local).unwrap();
    let rows = report.observations;
    let s = report.exchange_summary.unwrap();
    assert_eq!(rows[1].resumed_from_connection_index, None);
    assert_eq!(rows[2].resumed_from_connection_index, Some(1));
    assert_eq!((s.unlinked_resumptions, s.linked_resumptions), (1, 1));
    assert_eq!((s.completed_qos1, s.completed_qos2, s.reset), (1, 1, 1));
    assert_eq!(s.transactions[1].reset_at_connection_index, Some(1));
    assert_eq!(rows[1].events[1].transaction_index, Some(2));
    assert_eq!(rows[2].events[2].transaction_index, Some(2));
}

#[test]
fn a_link_rule_cannot_supply_a_missing_session_present_witness() {
    let start = "|> on :session, 0, flow: :reset, bind: :keep";
    let forced = changed(
        start,
        &format!("|> on :session, 0, :previous, flow: :link\n{start}"),
    );
    let mut trace: serde_json::Value = serde_json::from_str(RESUME).unwrap();
    trace["connections"][1]["events"][0]["frame"]["session_present"] = false.into();
    let text = trace.to_string();
    assert!(diagnose_with(&text, &forced).is_err());
    assert_eq!(
        diagnose(&text).unwrap().observations[1].resumed_from_connection_index,
        None
    );
}

#[test]
fn pending_index_projects_both_directions_and_drains_only_live_owners() {
    use super::{Binding, BoundIndexes, Scope::*, Side::*};
    let mut index = BoundIndexes::default();
    let mut rows = Vec::new();
    let start = Decision {
        bind: Binding::Replace,
        ..Decision::default()
    };
    for (sender, peer, id) in [
        (Client, Broker, 7),
        (Broker, Client, 7),
        (Client, Broker, 8),
    ] {
        let owner = rows.len();
        assert_eq!(
            index
                .slot_pending(SessionSender, sender, peer, id)
                .begin(start, &mut rows, || (sender, id)),
            Some(owner)
        );
        assert_eq!(
            index.slot_pending(SessionPeer, peer, sender, id).index(),
            Some(owner)
        );
    }
    let finish = Decision {
        bind: Binding::Release,
        ..Decision::default()
    };
    assert!(
        index
            .slot_pending(SessionPeer, Broker, Client, 7)
            .resolve(0, finish)
    );
    let mut live = index.drain_pending().collect::<Vec<_>>();
    live.sort_unstable();
    assert_eq!(live, [1, 2]);
    assert_eq!(index.drain_pending().count(), 0);
    assert_eq!(
        index.slot_pending(SessionSender, Broker, Client, 7).index(),
        None
    );
    assert_eq!(rows, [(Client, 7), (Broker, 7), (Client, 8)]);
}

#[test]
fn a_begin_witness_cannot_create_an_unbound_transaction() {
    let policy = changed(
        "1, :orphan, next: :await_puback, flow: :begin, bind: :replace",
        "1, :orphan, next: :await_puback, flow: :begin, bind: :keep",
    );
    assert!(matches!(
        diagnose_with(DUPLEX, &policy),
        Err(crate::InputError::InvalidReport)
    ));
}

#[test]
fn completion_cannot_silently_accept_a_creation_operation() {
    let policy = changed(
        ":puback, :state.await_puback, next: :complete, flow: :complete, relation: :completed, bind: :release",
        ":puback, :state.await_puback, next: :complete, flow: :complete, relation: :completed, bind: :replace",
    );
    assert!(matches!(
        diagnose_with(DUPLEX, &policy),
        Err(crate::InputError::InvalidReport)
    ));
}
