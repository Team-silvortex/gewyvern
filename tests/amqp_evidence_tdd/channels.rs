use super::*;

#[test]
fn publisher_confirms_are_not_consumer_acks_or_routing_receipts() {
    let r = read(sample!("channels"));
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!((r.connections, s.channel_lifetimes), (2, 4));
    assert_eq!(
        (
            r.totals.publishes,
            s.confirmed,
            s.publish_nacked,
            s.confirm_not_requested
        ),
        (7, 4, 2, 1)
    );
    assert_eq!((r.totals.broker_acks, r.totals.broker_nacks), (3, 2));
    assert_eq!(
        (s.consume_ok, s.delivery_acked, s.requeue_requested),
        (2, 3, 0)
    );
    assert_eq!((s.linked_returns, s.confirmed_returns), (1, 1));
    let e = &r.observations[0].events;
    assert_eq!(e[2].request_indexes, [1]);
    assert_eq!(e[5].request_indexes, [0]);
    assert_eq!(e[12].request_indexes, [6]);
    assert_eq!(e[13].request_indexes, [5]);
    assert_eq!(e[14].request_indexes, [2]);
    assert_eq!(e[15].request_indexes, [2, 7]);
    assert_eq!(e[16].request_indexes, [4, 9]);
    assert_eq!(e[17].request_indexes, [3]);
    assert_eq!(s.requests[2].outcome, Outcome::Confirmed);
    assert_eq!(s.requests[3].outcome, Outcome::PublishNacked);
    assert_eq!(s.requests[4].outcome, Outcome::DeliveryAcked);
    assert_eq!(s.requests[11].response_event_index, Some(1));
}

#[test]
fn stale_receipts_and_close_cannot_retire_a_reopened_channel() {
    let r = read(sample!("epochs"));
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.closed_unresolved, s.confirmed, s.delivery_acked),
        (2, 2, 1)
    );
    for index in [0, 2] {
        let req = &s.requests[index];
        assert_eq!(req.outcome, Outcome::ClosedUnresolved);
        assert_eq!(req.close_event_index, Some(3));
        assert_eq!(req.response_event_index, None);
    }
    for i in 7..=9 {
        let e = &r.observations[0].events[i];
        assert_eq!(e.issues, [Issue::RetiredChannel]);
        assert!(e.request_indexes.is_empty());
    }
    assert_eq!(s.requests[3].response_event_index, Some(10));
    assert_eq!(s.requests[5].response_event_index, Some(11));
    assert_eq!(s.requeue_requested, 0);
}

#[test]
fn missing_and_repeated_bulk_endpoints_leave_earlier_requests_pending() {
    let r = read(sample!("gaps"));
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.missing_context, s.ambiguous, s.pending), (2, 2, 1));
    assert_eq!(
        (
            s.confirmed,
            s.publish_nacked,
            s.delivery_acked,
            s.linked_returns
        ),
        (2, 0, 0, 0)
    );
    let e = &r.observations[0].events;
    for (j, why) in [
        (0, Issue::MissingPublishSequence),
        (4, Issue::UnknownTag),
        (6, Issue::AlreadySettled),
        (9, Issue::UnmatchedConsumeOk),
        (10, Issue::UnknownConsumer),
        (11, Issue::AmbiguousTag),
        (14, Issue::DuplicateTag),
        (15, Issue::AmbiguousTag),
        (16, Issue::UnlinkedReturn),
        (17, Issue::InvalidRedeliveryLink),
    ] {
        assert_eq!(e[j].issues, [why]);
    }
    assert_eq!(e[7].request_indexes, [1]);
    assert_eq!(e[5].request_indexes, [2]);
    assert_eq!(s.requests[3].response_event_index, Some(12));
}

#[test]
fn out_of_order_single_then_bulk_ack_or_nack_respects_both_tag_spaces() {
    for side in ["broker", "client"] {
        for n in 2..=7 {
            for single in 1..n {
                for negative in [false, true] {
                    for single_negative in [false, true] {
                        let mut events = vec![on(1, subscribe(0, false))];
                        for tag in 1..=n {
                            events.push(on(1, publish(tag)));
                            events.push(on(1, delivery(0, tag)));
                        }
                        let settle = |tag, multiple, negative| {
                            on(
                                1,
                                if negative {
                                    nack(side, tag, multiple, true)
                                } else {
                                    ack(side, tag, multiple)
                                },
                            )
                        };
                        let first = events.len();
                        events.push(settle(single, false, single_negative));
                        events.push(settle(n, true, negative));
                        let other = if side == "client" { "broker" } else { "client" };
                        events.push(on(1, ack(other, n, true)));
                        let r = run(events);
                        assert_eq!(r.assessment, Assessment::Observed);
                        let s = r.exchange_summary.unwrap();
                        let n = n as usize;
                        let neg = usize::from(negative) * (n - 1) + usize::from(single_negative);
                        assert_eq!(s.publish_nacked, if side == "broker" { neg } else { 0 });
                        assert_eq!(s.delivery_nacked, if side == "client" { neg } else { 0 });
                        assert_eq!(s.requeue_requested, s.delivery_nacked);
                        assert_eq!(s.confirmed + s.delivery_acked, 2 * n - neg);
                        for i in 1..=2 * n {
                            let sender = if i % 2 == 0 { "client" } else { "broker" };
                            let offset = if sender != side {
                                2
                            } else {
                                usize::from(i.div_ceil(2) != single as usize)
                            };
                            assert_eq!(s.requests[i].response_event_index, Some(first + offset));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn cumulative_delivery_dispositions_are_channel_wide_not_consumer_local() {
    let r = run(vec![
        on(1, subscribe(0, false)),
        on(1, subscribe(1, true)),
        on(1, subscribe(2, false)),
        on(1, delivery(0, 8)),
        on(1, delivery(1, 9)),
        on(1, delivery(2, 10)),
        on(1, nack("client", 9, true, true)),
        on(1, ack("client", 10, true)),
        on(1, ack("client", 0, true)),
        on(1, delivery(0, 11)),
        on(1, reject(11, false)),
    ]);
    let e = &r.observations[0].events;
    assert_eq!(e[6].issues, [Issue::NoAckExpected]);
    assert_eq!(e[7].request_indexes, [3, 5]);
    assert_eq!(e[8].issues, [Issue::NoOutstandingDeliveries]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.delivery_acked, s.auto_ack, s.rejected, s.without_requeue),
        (2, 1, 1, 1)
    );
    assert_eq!(s.requeue_requested, 0);
}

#[test]
fn late_duplicates_never_overwrite_first_results_or_take_a_neighbour() {
    let mut new = on(7, publish(1));
    new["epoch"] = json!(1);
    let mut receipt = on(7, ack("broker", 1, false));
    receipt["epoch"] = json!(1);
    let r = run(vec![
        on(7, publish(1)),
        on(7, ack("broker", 1, false)),
        on(7, publish(1)),
        on(7, nack("broker", 1, false, true)),
        on(7, publish(3)),
        on(7, publish(2)),
        on(7, publish(3)),
        on(7, ack("broker", 3, true)),
        on(7, publish(4)),
        on(7, publish(5)),
        on(7, ack("broker", 5, false)),
        new,
        receipt,
    ]);
    let e = &r.observations[0].events;
    for (i, why) in [
        (2, Issue::DuplicateTag),
        (3, Issue::AmbiguousTag),
        (5, Issue::NonMonotonicTag),
        (7, Issue::AmbiguousTag),
        (11, Issue::MissingClose),
    ] {
        assert_eq!(e[i].issues, [why]);
    }
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.ambiguous, s.confirmed, s.closed_unresolved), (4, 3, 0));
    assert_eq!(s.requests[0].response_event_index, Some(1));
    assert_eq!(s.superseded, 1);
    assert_eq!(s.requests[5].outcome, Outcome::Superseded);
    assert_eq!(s.requests[5].close_event_index, None);
    assert_eq!(s.requests[7].response_event_index, Some(12));
}

#[test]
fn channel_mode_and_subscription_cannot_be_guessed() {
    let subscribe_wait =
        json!({"type":"basic_consume","no_wait":false,"no_ack":false,"consumer_index":2});
    let ok = json!({"type":"basic_consume_ok","consumer_index":2});
    let unconfirmed = json!({"type":"basic_publish","mandatory":false,"confirm_mode":false});
    let r = run(vec![
        on(3, unconfirmed.clone()),
        on(3, publish(1)),
        on(3, unconfirmed),
        on(3, ack("broker", 1, false)),
        on(3, subscribe_wait.clone()),
        on(3, subscribe_wait),
        on(3, ok.clone()),
        on(3, delivery(2, 1)),
        on(4, subscribe(2, true)),
        on(4, ok),
        on(4, delivery(2, 1)),
        on(3, json!({"type":"channel_close"})),
        on(3, delivery(2, 2)),
    ]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.confirm_not_requested, s.confirmed, s.auto_ack),
        (1, 1, 1)
    );
    assert_eq!((s.missing_context, s.ambiguous), (2, 2));
    let e = &r.observations[0].events;
    assert_eq!(e[2].issues, [Issue::ConfirmModeLost]);
    assert_eq!(e[5].issues, [Issue::ReusedConsumer]);
    assert_eq!(e[6].issues, [Issue::UnmatchedConsumeOk]);
    assert_eq!(e[9].issues, [Issue::UnmatchedConsumeOk]);
    assert_eq!(e[12].issues, [Issue::RetiredChannel]);
}
