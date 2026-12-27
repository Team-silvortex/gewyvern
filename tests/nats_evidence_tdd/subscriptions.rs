use super::*;

#[test]
fn ordinary_fanout_and_queue_selection_are_independent_per_publication() {
    let report = read(sample!("fanout"));
    assert_eq!(report.assessment, Assessment::Observed);
    let s = report.exchange_summary.unwrap();
    assert_eq!((s.publishes.len(), s.subscriptions.len()), (3, 5));
    assert_eq!((s.ordinary_deliveries, s.queue_deliveries), (4, 6));
    assert_eq!(s.publishes[0].delivery_orders, [11, 12, 13, 14]);
    assert_eq!(s.publishes[1].delivery_orders, [21, 22, 23, 24]);
    assert_eq!(s.publishes[2].delivery_orders, [31, 32]);
    assert_eq!(s.subscriptions[2].delivery_orders, [12]);
    assert_eq!(s.subscriptions[3].delivery_orders, [21, 32]);
    assert_eq!(
        (report.totals.messages, report.totals.header_messages),
        (10, 4)
    );
    assert_eq!(
        (report.totals.header_bytes, report.totals.payload_bytes),
        (64, 38)
    );
}

#[test]
fn stale_delivery_unsubscribe_and_group_conflict_cannot_claim_a_new_slot() {
    let report = read(sample!("epochs"));
    assert_eq!(report.gap_connection_indexes, [1, 2]);
    let s = report.exchange_summary.as_ref().unwrap();
    assert_eq!(
        (
            s.queue_deliveries,
            s.queue_conflicts,
            s.duplicate_deliveries,
            s.unlinked_messages
        ),
        (4, 1, 1, 4)
    );
    assert_eq!(link(&report, 5).issues, [Issue::QueueConflict]);
    assert_eq!(link(&report, 6).issues, [Issue::DuplicateDelivery]);
    for i in [9, 11, 21] {
        assert_eq!(link(&report, i).issues, [Issue::RetiredSubscription]);
        assert_eq!(link(&report, i).subscription_index, None);
    }
    assert_eq!(s.subscriptions[0].state, SubscriptionState::Unsubscribed);
    assert_eq!(s.subscriptions[2].state, SubscriptionState::LimitReached);
    assert_eq!(s.subscriptions[2].delivery_orders, [12, 16]);
    assert_eq!(s.subscriptions[2].end_order, Some(16));
    assert_eq!(s.publishes[3].delivery_orders, [22]);
}

#[test]
fn filters_use_token_boundaries_and_greater_than_needs_a_nonempty_suffix() {
    for (filter, subject, hits) in [
        (json!([1, "*"]), json!([1, 2]), true),
        (json!([1, "*"]), json!([1, 2, 3]), false),
        (json!([1, ">"]), json!([1]), false),
        (json!([1, ">"]), json!([1, 2]), true),
        (json!([1, ">"]), json!([2, 2]), false),
        (json!(["*", "*", ">"]), json!([0, 1]), false),
        (json!(["*", "*", ">"]), json!([0, 1, 2, 3]), true),
        (json!([1, 2]), json!([1, 2, 3]), false),
        (json!([1, 2]), json!([1]), false),
        (json!([">"]), json!([0]), true),
    ] {
        let report = run(vec![vec![
            at(1, sub(1, filter)),
            at(2, publish(subject.clone())),
            at(3, msg(1, subject, 2)),
        ]]);
        assert_eq!(report.assessment == Assessment::Observed, hits);
        assert_eq!(
            report
                .exchange_summary
                .as_ref()
                .unwrap()
                .ordinary_deliveries,
            usize::from(hits)
        );
        if !hits {
            assert_eq!(link(&report, 3).issues, [Issue::FilterMismatch]);
        }
    }
}

#[test]
fn same_sid_and_group_numbers_on_different_connections_do_not_alias_each_other() {
    let mut rows = vec![vec![
        at(50, publish(json!([1]))),
        at(60, publish(json!([1]))),
    ]];
    for i in 1..=8 {
        let mut subscribe = sub(1, json!([1]));
        if i > 4 {
            subscribe["queue"] = json!(i % 2);
        }
        rows.push(vec![
            at(i, subscribe),
            at(50 + i, msg(1, json!([1]), 50)),
            at(60 + 9 - i, msg(1, json!([1]), 60)),
        ]);
    }
    let report = run(rows);
    let s = report.exchange_summary.as_ref().unwrap();
    assert_eq!(
        (s.ordinary_deliveries, s.queue_deliveries, s.queue_conflicts),
        (8, 4, 4)
    );
    assert_eq!(s.publishes[0].delivery_orders, [51, 52, 53, 54, 55, 56]);
    assert_eq!(s.publishes[1].delivery_orders, [61, 62, 65, 66, 67, 68]);
    for order in [57, 58, 63, 64] {
        assert_eq!(link(&report, order).issues, [Issue::QueueConflict]);
        assert_eq!(link(&report, order).publish_index, None);
    }
}

#[test]
fn missing_publication_or_mismatched_metadata_does_not_consume_a_recipient() {
    let bad = |key: &str, value: Value| {
        let mut v = msg(1, json!([1]), 2);
        v[key] = value;
        v
    };
    let r = run(vec![vec![
        at(1, sub(1, json!([">"]))),
        at(2, publish(json!([1]))),
        at(3, bad("header_bytes", json!(12))),
        at(4, bad("payload_bytes", json!(1))),
        at(5, bad("subject", json!([2]))),
        at(6, bad("reply_subject", json!([8]))),
        at(
            7,
            json!({"type":"message","sid":1,"subject":[1],"payload_bytes":0}),
        ),
        at(8, msg(1, json!([1]), 9)),
        at(9, publish(json!([1]))),
        at(10, msg(1, json!([1]), 9)),
        at(11, msg(1, json!([1]), 2)),
    ]]);
    for order in 3..=8 {
        assert_eq!(
            link(&r, order).issues,
            [if order < 7 {
                Issue::PublishMismatch
            } else {
                Issue::MissingPublish
            }]
        );
        assert_eq!(link(&r, order).subscription_index, Some(0));
        assert_eq!(link(&r, order).publish_index, None);
    }
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.publishes[0].delivery_orders, [11]);
    assert_eq!(s.publishes[1].delivery_orders, [10]);
}

#[test]
fn active_collision_quarantines_sid_until_explicit_new_epoch() {
    let fresh = |epoch| json!({"type":"subscribe","sid":1,"filter":[1],"epoch":epoch});
    let r = run(vec![vec![
        at(1, sub(1, json!([1]))),
        at(2, sub(1, json!([1]))),
        at(3, publish(json!([1]))),
        at(4, msg(1, json!([1]), 3)),
        at(5, fresh(1)),
        at(6, fresh(2)),
        at(7, fresh(1)),
        at(
            8,
            json!({"type":"message","sid":1,"epoch":2,"subject":[1],"payload_bytes":0,"publish_order":3}),
        ),
        at(9, msg(7, json!([1]), 3)),
        at(10, publish(json!([1]))),
        at(
            11,
            json!({"type":"message","sid":1,"epoch":2,"subject":[1],"payload_bytes":0,"publish_order":10}),
        ),
    ]]);
    for (order, issue) in [
        (2, Issue::ReusedSid),
        (4, Issue::RetiredSubscription),
        (6, Issue::MissingUnsubscribe),
        (7, Issue::RetiredSubscription),
        (8, Issue::SubscriptionTooNew),
        (9, Issue::UnknownSid),
    ] {
        assert_eq!(link(&r, order).issues, [issue]);
    }
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.subscriptions[0].state, SubscriptionState::Ambiguous);
    assert_eq!(s.subscriptions[1].state, SubscriptionState::Superseded);
    assert_eq!(s.subscriptions[1].end_order, None);
    assert_eq!(s.publishes[1].delivery_orders, [11]);
}

#[test]
fn unlinked_receipts_count_toward_the_limit_but_not_a_later_subscription() {
    let mut fresh = msg(1, json!([1]), 6);
    fresh["epoch"] = json!(1);
    let r = run(vec![vec![
        at(1, sub(1, json!([1]))),
        at(2, msg(1, json!([1]), 99)),
        at(3, json!({"type":"unsubscribe","sid":1,"max_messages":1})),
        at(
            4,
            json!({"type":"subscribe","sid":1,"epoch":1,"filter":[1]}),
        ),
        at(5, json!({"type":"unsubscribe","sid":1})),
        at(6, publish(json!([1]))),
        at(7, fresh.clone()),
        at(
            8,
            json!({"type":"unsubscribe","sid":1,"epoch":1,"max_messages":3}),
        ),
        at(9, json!({"type":"unsubscribe","sid":1,"epoch":1})),
        at(10, fresh),
    ]]);
    assert_eq!(link(&r, 2).issues, [Issue::MissingPublish]);
    assert_eq!(link(&r, 2).subscription_index, Some(0));
    for order in [5, 10] {
        assert_eq!(link(&r, order).issues, [Issue::RetiredSubscription]);
        assert_eq!(link(&r, order).subscription_index, None);
    }
    let s = r.exchange_summary.unwrap();
    let [old, new] = s.subscriptions.as_slice() else {
        panic!("expected two epochs")
    };
    assert_eq!(
        (old.state, old.end_order),
        (SubscriptionState::LimitReached, Some(3))
    );
    assert_eq!(
        (new.state, new.end_order),
        (SubscriptionState::Unsubscribed, Some(9))
    );
    assert_eq!(old.delivery_orders, [2]);
    assert_eq!(new.delivery_orders, [7]);
    assert_eq!(new.max_messages, None);
    assert_eq!(s.publishes[0].delivery_orders, [7]);
}
