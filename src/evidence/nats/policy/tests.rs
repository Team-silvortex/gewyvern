use super::{Counts, ExchangeSummary, Outcome, Policy, SOURCE, compiled};
use crate::oracle::bank;
use crate::{Frame, Saved, read};
use serde_json::json;

const BACKEND: &str =
    include_str!("../../../../docs/fixtures/nats-evidence-backend-synthetic.json");
const REQUESTS: &str =
    include_str!("../../../../docs/fixtures/nats-evidence-requests-synthetic.json");
const EPOCHS: &str = include_str!("../../../../docs/fixtures/nats-evidence-epochs-synthetic.json");
const REUSE: &str = include_str!("../../../../docs/fixtures/nats-evidence-reuse-synthetic.json");

fn changed(from: &str, to: &str) -> Policy {
    assert_eq!(SOURCE.matches(from).count(), 1);
    Policy::compile(&SOURCE.replace(from, to)).unwrap()
}

#[test]
fn generated_banks_match_the_report_and_keep_host_fields_read_only() {
    bank(SOURCE, "count", Counts::apply);
    bank(SOURCE, "extra", Counts::apply);
    bank(SOURCE, "tally", ExchangeSummary::apply);
    assert!(Policy::compile(&SOURCE.replace("tally: :late_replies", "tally: :publishes")).is_err());
}

#[test]
fn a_counter_edit_reaches_both_inputs_without_creating_exchange_evidence() {
    let policy = changed(", extra: :empty_payloads", "");
    for input in [BACKEND, REQUESTS] {
        let old = read(input, compiled()).unwrap();
        let new = read(input, &policy).unwrap();
        assert_eq!(old.totals.empty_payloads, new.totals.empty_payloads + 1);
        assert_eq!(old.totals.header_messages, new.totals.header_messages);
        assert_eq!(old.totals.messages, new.totals.messages);
        assert_eq!(old.totals.payload_bytes, new.totals.payload_bytes);
        assert_eq!(old.totals.header_bytes, new.totals.header_bytes);
        assert_eq!(json!(old.observations), json!(new.observations));
        assert_eq!(json!(old.exchange_summary), json!(new.exchange_summary));
    }
    assert!(read(BACKEND, &policy).unwrap().exchange_summary.is_none());
}

#[test]
fn changing_late_receipt_does_not_reassign_an_inbox_or_manufacture_delivery() {
    let policy = changed(
        "mark: :late, tally: :late_replies",
        "next: :answered, tally: :replies_received",
    );
    let old = read(REUSE, compiled()).unwrap();
    let new = read(REUSE, &policy).unwrap();
    assert_eq!(json!(old.observations), json!(new.observations));
    let prior = old.exchange_summary.unwrap();
    let s = new.exchange_summary.unwrap();
    assert_eq!(json!(prior.publishes), json!(s.publishes));
    assert_eq!(prior.requests[0].outcome, Outcome::TimedOut);
    assert_eq!(s.requests[0].outcome, Outcome::Answered);
    assert_eq!(s.requests[0].reply_orders, [8]);
    assert_eq!(s.requests[0].terminal_order, Some(3));
    assert_eq!(s.requests[1].reply_orders, [10]);
    assert_eq!(s.requests[2].outcome, Outcome::Pending);
    assert_eq!((s.late_replies, s.replies_received, s.answered), (0, 2, 2));
}

#[test]
fn projection_marks_only_the_origin_and_does_not_change_a_terminal() {
    let policy = changed("tally: :answered", "tally: :pending, mark: :gap");
    let old = read(REQUESTS, compiled()).unwrap();
    let new = read(REQUESTS, &policy).unwrap();
    assert!(old.gap_connection_indexes.is_empty());
    assert_eq!(new.gap_connection_indexes, [0]);
    let s = new.exchange_summary.unwrap();
    assert_eq!(
        json!(old.exchange_summary.unwrap().requests),
        json!(s.requests)
    );
    assert_eq!((s.answered, s.pending), (0, 2));
}

#[test]
fn internal_selectors_never_become_wire_events() {
    for token in [
        "link",
        "receipt",
        "summary",
        "finish",
        "late",
        "notification",
        "resolve",
        "advance",
        "claim",
        "bind",
        "scope",
    ] {
        let marker = json!({"type":token});
        assert!(serde_json::from_value::<Frame>(marker.clone()).is_err());
        assert!(serde_json::from_value::<Saved>(marker).is_err());
    }
}

#[test]
fn requiring_explicit_order_does_not_lose_an_explicit_response() {
    let strict = changed("scope: :timeline_inbox", "scope: :request_order");
    let normal = read(REQUESTS, compiled())
        .unwrap()
        .exchange_summary
        .unwrap();
    let after = read(REQUESTS, &strict).unwrap().exchange_summary.unwrap();
    for (s, implicit) in [(&normal, Some(1)), (&after, None)] {
        assert_eq!(
            s.publishes[s.publish_at(15).unwrap()].request_index,
            implicit
        );
        assert_eq!(
            s.publishes[s.publish_at(19).unwrap()].request_index,
            Some(0)
        );
    }
    assert_eq!(after.requests[1].outcome, Outcome::Pending);
    assert_eq!(after.requests[0].reply_orders, [20]);
}

#[test]
fn repeated_sid_and_expiring_a_subscription_are_separate_decisions() {
    use crate::SubscriptionState;
    let events = json!([
        {"order":1,"frame":{"type":"subscribe","sid":1,"filter":[1]}},
        {"order":2,"frame":{"type":"subscribe","sid":1,"filter":[1]}},
        {"order":3,"frame":{"type":"unsubscribe","sid":1}}
    ]);
    let text = json!({"schema_version":1, "kind":"nats_core_exchange_trace",
        "connections":[{"events":events}]})
    .to_string();
    let harmless = changed(
        "subscription: :ambiguous, issue: :reused_sid",
        "issue: :reused_sid",
    );
    for (rules, state) in [
        (compiled(), SubscriptionState::Ambiguous),
        (&harmless, SubscriptionState::Unsubscribed),
    ] {
        let report = read(&text, rules).unwrap();
        let summary = report.exchange_summary.unwrap();
        assert_eq!(summary.subscriptions.len(), 1);
        assert_eq!(summary.subscriptions[0].state, state);
    }
}

#[test]
fn a_conflict_can_be_reclassified_but_does_not_grant_a_second_delivery() {
    let reclassify = changed(
        "issue: :queue_conflict, tally: :queue_conflicts",
        "issue: :duplicate_delivery, tally: :duplicate_deliveries",
    );
    let before = read(EPOCHS, compiled()).unwrap().exchange_summary.unwrap();
    let after = read(EPOCHS, &reclassify).unwrap().exchange_summary.unwrap();
    assert_eq!(
        (before.queue_conflicts, before.duplicate_deliveries),
        (1, 1)
    );
    assert_eq!((after.queue_conflicts, after.duplicate_deliveries), (0, 2));
    assert_eq!(before.queue_deliveries, after.queue_deliveries);
    assert_eq!(json!(before.publishes), json!(after.publishes));
    assert_eq!(json!(before.subscriptions), json!(after.subscriptions));
}

#[test]
fn an_explicit_order_never_falls_back_to_a_matching_inbox() {
    let missing = changed("|> on :resolve, :explicit, scope: :request_order", "");
    let after = read(REQUESTS, &missing).unwrap().exchange_summary.unwrap();
    assert_eq!(
        after.publishes[after.publish_at(19).unwrap()].request_index,
        None
    );
    assert_eq!(
        after.publishes[after.publish_at(15).unwrap()].request_index,
        Some(1)
    );
    assert_eq!(after.requests[0].response_publish_orders, [21]);
    assert_eq!(after.requests[0].reply_orders, [22]);
    assert_eq!(after.requests[0].terminal_order, Some(22));
}

#[test]
fn dropping_a_conflict_rule_does_not_manufacture_an_extra_claim() {
    let before = read(EPOCHS, compiled()).unwrap().exchange_summary.unwrap();
    for row in [
        "|> on :claim, :duplicate, issue: :duplicate_delivery, tally: :duplicate_deliveries",
        "|> on :claim, :group_taken, issue: :queue_conflict, tally: :queue_conflicts",
    ] {
        let missing = changed(row, "");
        let s = read(EPOCHS, &missing).unwrap().exchange_summary.unwrap();
        assert_eq!(s.queue_deliveries, before.queue_deliveries);
        assert_eq!(s.unlinked_messages, before.unlinked_messages);
        assert_eq!(json!(s.publishes), json!(before.publishes));
    }
}

#[test]
fn a_missing_epoch_guard_cannot_let_an_old_subscription_take_over() {
    let missing = changed("|> on :subscribe, :older, issue: :retired_subscription", "");
    let text = json!({"schema_version":1,"kind":"nats_core_exchange_trace",
        "connections":[{"events":[
            {"order":1,"frame":{"type":"subscribe","sid":1,"epoch":2,"filter":[1]}},
            {"order":2,"frame":{"type":"subscribe","sid":1,"epoch":1,"filter":[1]}},
            {"order":3,"frame":{"type":"publish","subject":[1],"payload_bytes":0}},
            {"order":4,"frame":{"type":"message","sid":1,"epoch":2,"subject":[1],"publish_order":3,"payload_bytes":0}}
        ]}]}).to_string();
    for rules in [compiled(), &missing] {
        let s = read(&text, rules).unwrap().exchange_summary.unwrap();
        assert_eq!(s.subscriptions.len(), 1);
        assert_eq!(s.subscriptions[0].delivery_orders, [4]);
        assert_eq!(s.events_with_issues, 1);
    }
}

#[test]
fn generated_indexes_separate_aliases_epochs_and_distinct_claims() {
    use super::{Binding, BoundIndexes, Decision, Subject};
    let mut idx = BoundIndexes::default();
    let mut rows = Vec::new();
    let key: Subject = serde_json::from_str("[7,8]").unwrap();
    let other: Subject = serde_json::from_str("[7,9]").unwrap();
    assert_eq!(idx.lookup_inboxes(&key), None);
    assert_eq!(idx.bind_inboxes(&key, &mut rows, 11), 0);
    assert_eq!(idx.lookup_inboxes(&key), Some(Some(0)));
    for n in [1, 2] {
        assert_eq!(idx.bind_inboxes(&key, &mut rows, 11 + n), n);
        assert_eq!(idx.lookup_inboxes(&key), Some(None));
    }
    assert_eq!(idx.lookup_inboxes(&other), None);
    assert_eq!(rows, [11, 12, 13]);

    let mut subs = Vec::new();
    let start = Decision {
        bind: Binding::Replace,
        ..Decision::default()
    };
    for connection in 0..2 {
        assert_eq!(
            idx.slot_sids(connection, 7)
                .begin(start, &mut subs, || connection),
            Some(connection)
        );
        assert!(idx.claim_recipients(11, connection));
        assert!(!idx.claim_recipients(11, connection));
        assert!(idx.claim_groups(11, connection as u32));
        assert!(!idx.claim_groups(11, connection as u32));
    }
    assert_eq!(idx.slot_sids(0, 7).index(), Some(0));
    assert_eq!(idx.slot_sids(1, 7).index(), Some(1));
    assert_eq!(idx.slot_sids(0, 8).index(), None);
    assert_eq!(
        idx.slot_sids(0, 7)
            .begin(Decision::default(), &mut subs, || panic!(
                "keep is not a new subscription"
            )),
        None
    );
    assert_eq!(subs, [0, 1]);
}
