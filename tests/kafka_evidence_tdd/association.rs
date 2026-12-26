use super::*;

#[test]
fn partition_order_and_broker_error_matrix() {
    let keys = [(0, 0), (0, 1), (1, 0)];
    for acks in [-1, 1] {
        for mask in 0_u8..8 {
            let mut replies = Vec::new();
            let mut batches = Vec::new();
            for (i, (t, p)) in keys.iter().copied().enumerate() {
                batches.push(batch(t, p, 1 << i));
                replies.push(reply(t, p, if mask & (1 << i) == 0 { 0 } else { 7 }));
            }
            for order in [
                [0, 1, 2],
                [0, 2, 1],
                [1, 2, 0],
                [1, 0, 2],
                [2, 0, 1],
                [2, 1, 0],
            ] {
                let r = read(vec![vec![
                    send(i32::MIN, acks, batches.clone()),
                    response(i32::MIN, order.map(|i| replies[i].clone()).into()),
                ]]);
                assert_eq!(r.assessment, Assessment::Observed);
                let s = r.exchange_summary.unwrap();
                assert_eq!(s.acknowledged_records, u64::from(7 - mask));
                assert_eq!(s.partition_errors, mask.count_ones() as usize);
                assert_eq!(
                    s.requests[0].outcome,
                    match mask {
                        0 => Outcome::Acknowledged,
                        7 => Outcome::AllErrors,
                        _ => Outcome::PartialSuccess,
                    }
                );
            }
        }
    }
}

#[test]
fn no_ack_never_consumes_a_response_or_marks_a_batch_delivered() {
    let q = |id, acks| send(id, acks, vec![batch(0, 0, 6)]);
    let ack = |id| response(id, vec![reply(0, 0, 0)]);
    let r = read(vec![vec![
        q(4, 0),
        q(5, 1),
        q(6, 0),
        ack(5),
        q(4, -1),
        ack(4),
    ]]);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.no_ack_required, s.acknowledged, s.acknowledged_records),
        (2, 2, 12)
    );
    for i in [0, 2] {
        assert_eq!(
            s.requests[i].partitions[0].outcome,
            PartitionOutcome::NoAckRequired
        );
        assert_eq!(s.requests[i].response_event_index, None);
        assert_eq!(s.batches[i].acknowledgements, 0);
    }
    let r = read(vec![vec![
        q(4, 1),
        ack(4),
        q(4, 0),
        ack(4),
        q(4, 1),
        ack(4),
    ]]);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(
        r.observations[0].events[3].issue,
        Some(Issue::NoAckExpected)
    );
    assert_eq!(r.exchange_summary.unwrap().acknowledged, 2);
}

#[test]
fn simultaneous_id_reuse_and_duplicates_are_local_to_that_id_on_that_socket() {
    let r = diagnose(sample!("collision")).unwrap();
    check_links(&r);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0]);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.ambiguous, s.unlinked_events, s.acknowledged), (2, 4, 2));
    assert_eq!((s.retries, s.late_responses, s.client_timeouts), (1, 0, 1));
    let events = &r.observations[0].events;
    for i in [0, 1] {
        assert_eq!(s.requests[i].outcome, Outcome::Ambiguous);
        assert_eq!(s.requests[i].response_event_index, None);
        assert_eq!(
            s.requests[i].partitions[0].outcome,
            PartitionOutcome::Unknown
        );
    }
    for j in [3, 5] {
        assert_eq!(events[j].issue, Some(Issue::AmbiguousCorrelation));
        assert_eq!(events[j].request_index, None);
    }
    assert_eq!(events[7].issue, Some(Issue::RepeatedResponse));
    assert_eq!(events[9].issue, Some(Issue::NoAckExpected));
    assert_eq!(s.requests[2].response_event_index, Some(6));
    assert_eq!(s.requests[4].response_event_index, Some(1));
    assert_eq!(s.requests[4].request_at.connection_index, 1);
    assert_eq!(r.observations[1].events[1].request_index, Some(4));
}

#[test]
fn an_inversion_marks_coverage_not_a_fifo_match() {
    let r = read(vec![vec![
        send(-1, 1, vec![batch(0, 0, 6)]),
        send(0, 1, vec![batch(0, 0, 3)]),
        response(0, vec![reply(0, 0, 29)]),
        response(-1, vec![reply(0, 0, 0)]),
    ]]);
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.out_of_order_responses, 1);
    assert_eq!(s.requests[0].response_event_index, Some(3));
    assert_eq!(s.requests[1].partitions[0].error.as_ref().unwrap().code, 29);
    assert_eq!(s.acknowledged_records, 6);
}

#[test]
fn duplicate_or_misdirected_timeouts_do_not_affect_new_requests() {
    let r = read(vec![vec![
        send(77, 1, vec![batch(0, 0, 1)]),
        response(77, vec![reply(0, 0, 0)]),
        send(77, 1, vec![batch(0, 0, 2)]),
        timeout(77, 0),
        timeout(78, 2),
        timeout(77, 2),
        timeout(77, 2),
        response(77, vec![reply(0, 0, 7)]),
        timeout(77, 2),
    ]]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.late_responses, s.client_timeouts, s.unlinked_events),
        (1, 1, 4)
    );
    assert_eq!(s.requests[1].timeout_event_index, Some(5));
    assert_eq!(s.requests[1].outcome, Outcome::AllErrors);
    for i in [3, 4, 6, 8] {
        assert_eq!(
            r.observations[0].events[i].issue,
            Some(Issue::UnmatchedTimeout)
        );
    }
}

#[test]
fn absent_partitions_are_unknown_even_with_duplicate_responses() {
    let r = read(vec![vec![
        send(0, 1, vec![batch(0, 0, 6)]),
        response(0, vec![]),
        response(0, vec![reply(0, 0, 0)]),
        send(1, 1, vec![batch(0, 0, 1)]),
        response(1, vec![reply(0, 0, 0), reply(1, 0, 7)]),
    ]]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!((s.incomplete, s.partial_success, s.acknowledged), (2, 0, 0));
    assert_eq!(
        (
            s.unknown_partitions,
            s.acknowledged_partitions,
            s.partition_errors
        ),
        (1, 1, 0)
    );
    assert_eq!(s.acknowledged_records, 1);
    assert_eq!(s.unexpected_partitions, 1);
    assert_eq!(
        r.observations[0].events[2].issue,
        Some(Issue::RepeatedResponse)
    );
}
