use super::*;

#[test]
fn explicit_return_survives_a_missing_or_ambiguous_confirm_sequence() {
    let ret = |i| json!({"type":"basic_return","reply_code":312,"publish_event_index":i});
    let r = run(vec![
        on(
            1,
            json!({"type":"basic_publish","mandatory":true,"confirm_mode":true}),
        ),
        on(1, ret(0)),
        on(1, publish(2)),
        on(1, publish(2)),
        on(1, ret(3)),
        on(1, ack("broker", 2, false)),
    ]);
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.linked_returns, s.confirmed_returns, s.confirmed),
        (2, 0, 0)
    );
    assert_eq!((s.missing_context, s.ambiguous), (1, 2));
    assert_eq!(r.observations[0].events[1].request_indexes, [0]);
    assert_eq!(r.observations[0].events[4].request_indexes, [2]);
}

fn linked(tag: u64, source: usize) -> Value {
    let mut d = delivery(0, tag);
    d["redelivered"] = json!(true);
    d["redelivery_of"] = json!({"connection_index":0,"event_index":source});
    d
}

#[test]
fn a_bulk_nack_can_lead_to_different_channels_without_linking_by_tag() {
    let r = read(sample!("redelivery"));
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            r.totals.deliveries,
            s.delivery_acked,
            s.delivery_nacked,
            s.rejected,
            s.auto_ack
        ),
        (9, 3, 3, 2, 1)
    );
    assert_eq!((r.totals.client_nacks, r.totals.client_rejects), (2, 2));
    assert_eq!((s.requeue_requested, s.without_requeue), (3, 2));
    assert_eq!((r.totals.redelivered_flags, s.linked_redeliveries), (4, 3));
    for (to, from) in [(8, Some(3)), (9, None), (10, Some(4)), (12, Some(6))] {
        assert!(
            matches!(s.requests[to].operation,Operation::Delivery{redelivery_of_request_index,..} if redelivery_of_request_index==from)
        );
    }
    let events = &r.observations[0].events;
    assert_eq!(events[10].request_indexes, [4, 6]);
    assert_eq!(events[11].request_indexes, [7]);
    assert_eq!(events[14].request_indexes, [8, 9]);
    assert_eq!(s.requests[5].outcome, Outcome::AutoAck);
    assert_eq!(s.requests[5].response_event_index, None);
}

#[test]
fn a_redelivered_flag_is_not_identity_and_requeue_is_not_redelivery() {
    let mut flagged = delivery(0, 2);
    flagged["redelivered"] = json!(true);
    let r = run(vec![
        on(5, subscribe(0, false)),
        on(5, delivery(0, 1)),
        on(5, reject(1, true)),
        on(5, flagged),
        on(5, ack("client", 2, false)),
    ]);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.requeue_requested,
            r.totals.redelivered_flags,
            s.linked_redeliveries
        ),
        (1, 1, 0)
    );
    assert_eq!(s.delivery_acked, 1);
}

#[test]
fn invalid_forked_or_future_references_do_not_reassign_a_delivery() {
    let r = run(vec![
        on(1, subscribe(0, false)),
        on(1, delivery(0, 1)),
        on(1, linked(2, 1)),
        on(1, reject(1, true)),
        on(1, linked(3, 1)),
        on(1, linked(4, 1)),
        on(1, reject(3, true)),
        on(1, linked(5, 4)),
        on(1, reject(2, false)),
        on(1, linked(6, 2)),
        on(1, linked(7, 3)),
        on(1, linked(8, 12)),
        on(1, linked(9, 12)),
        on(1, ack("client", 0, true)),
    ]);
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.requeue_requested,
            s.linked_redeliveries,
            s.rejected,
            s.delivery_acked
        ),
        (2, 2, 3, 6)
    );
    let e = &r.observations[0].events;
    for j in [2, 9, 10, 11, 12] {
        assert_eq!(e[j].issues, [Issue::InvalidRedeliveryLink]);
    }
    assert_eq!(e[5].issues, [Issue::RepeatedRedeliveryLink]);
    assert_eq!(e[13].request_indexes, [4, 5, 6, 7, 8, 9]);
}

#[test]
fn return_is_a_separate_observation_not_the_next_or_previous_confirm() {
    let ret = |i| json!({"type":"basic_return","reply_code":312,"publish_event_index":i});
    let mut optional = publish(2);
    optional["mandatory"] = json!(false);
    let r = run(vec![
        on(1, publish(1)),
        on(1, optional),
        on(2, publish(1)),
        on(2, ret(0)),
        on(1, ret(1)),
        on(2, ret(2)),
        on(2, ret(2)),
        on(1, ack("broker", 2, true)),
        on(1, ret(0)),
        on(2, nack("broker", 1, false, true)),
        on(
            3,
            json!({"type":"basic_publish","mandatory":true,"confirm_mode":false}),
        ),
        on(3, ret(10)),
        on(3, ack("broker", 1, false)),
    ]);
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.linked_returns, s.confirmed_returns, s.requeue_requested),
        (2, 0, 0)
    );
    assert_eq!(
        (s.confirmed, s.publish_nacked, s.confirm_not_requested),
        (2, 1, 1)
    );
    let e = &r.observations[0].events;
    for j in [3, 4, 6, 8] {
        assert_eq!(e[j].issues, [Issue::UnlinkedReturn]);
        assert!(e[j].request_indexes.is_empty());
    }
    assert_eq!(e[12].issues, [Issue::UnknownTag]);
    assert_eq!(e[5].request_indexes, [2]);
    assert_eq!(e[11].request_indexes, [3]);
}
