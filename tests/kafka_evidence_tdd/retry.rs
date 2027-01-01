use super::*;
use gewyvern::evidence::kafka::{compare_acknowledged_batches, diagnose_with_client_completed};

#[test]
fn retry_prefixes_count_late_and_error_responses_but_a_positive_batch_only_once() {
    let input: Value = serde_json::from_str(sample!("retry")).unwrap();
    let events = input["connections"][0]["events"].as_array().unwrap();
    let completions = [0, 0, 0, 1, 2, 2, 3, 3, 4];
    assert_eq!(events.len(), completions.len());
    for (i, count) in completions.into_iter().enumerate() {
        let text = trace(vec![events[..=i].to_vec()]).to_string();
        let report = diagnose_with_client_completed(&text, count).unwrap();
        let both = compare_acknowledged_batches(report, u64::from(i >= 3)).unwrap();
        assert_eq!(
            both.report.completion_check.unwrap().absolute_difference,
            0,
            "at {i}"
        );
        assert_eq!(both.batch_ack_check.absolute_difference, 0, "at {i}");
        assert_eq!(
            both.report.assessment == Assessment::Observed,
            matches!(i, 4 | 6 | 8),
            "at {i}"
        );
        assert_eq!(both.report.incomplete, None);
    }
}

#[test]
fn a_late_ack_and_a_retry_ack_are_two_attempts_not_two_logical_batches() {
    let r = diagnose(sample!("retry")).unwrap();
    check_links(&r);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.client_timeouts, s.late_responses, s.timed_out),
        (1, 1, 0)
    );
    assert_eq!(
        (
            s.acknowledged_partitions,
            s.acknowledged_batches,
            s.acknowledged_records
        ),
        (2, 1, 4)
    );
    assert_eq!(
        (s.acknowledged_on_retry, s.multiple_acknowledgements),
        (0, 1)
    );
    assert_eq!(s.requests[0].timeout_event_index, Some(1));
    assert_eq!(s.requests[0].response_event_index, Some(3));
    assert_eq!(s.requests[1].response_event_index, Some(4));
    assert_eq!(s.requests[2].correlation_id, s.requests[0].correlation_id);
    assert_eq!(s.requests[2].response_event_index, Some(6));
    assert_eq!(s.batches[1].errors, 2);
    assert_eq!(s.batches[1].acknowledgements, 0);
    assert_eq!(s.errors_by_code[&7], 1);
    assert_eq!(s.errors_by_code[&46], 1);
}

#[test]
fn a_retry_reply_arriving_first_does_not_consume_the_original_or_hide_the_order_gap() {
    for (original_code, retry_code) in [(0, 0), (0, 6), (7, 0), (7, 6)] {
        for inverted in [false, true] {
            let mut row = vec![
                send(100, -1, vec![batch(0, 7, 11)]),
                timeout(100, 0),
                send(101, -1, vec![retry(batch(0, 7, 11), 0, 0)]),
                response(100, vec![reply(0, 7, original_code)]),
                response(101, vec![reply(0, 7, retry_code)]),
            ];
            if inverted {
                row.swap(3, 4);
            }
            let r = read(vec![row]);
            let s = r.exchange_summary.unwrap();
            assert_eq!(r.assessment == Assessment::Gaps, inverted);
            assert_eq!(s.out_of_order_responses, usize::from(inverted));
            assert_eq!(
                s.requests[0].response_event_index,
                Some(3 + usize::from(inverted))
            );
            assert_eq!(
                s.requests[1].response_event_index,
                Some(4 - usize::from(inverted))
            );
            assert_eq!((s.retries, s.client_timeouts, s.late_responses), (1, 1, 1));
            let first = [original_code, retry_code]
                .iter()
                .position(|&code| code == 0);
            assert_eq!(
                s.batches[0]
                    .first_acknowledged_attempt
                    .map(|a| a.request_index),
                first
            );
            assert_eq!(s.acknowledged_on_retry, usize::from(first == Some(1)));
            assert_eq!(s.acknowledged_records, if first.is_some() { 11 } else { 0 });
            assert_eq!(
                s.multiple_acknowledgements,
                usize::from(original_code == 0 && retry_code == 0)
            );
        }
    }
}

#[test]
fn no_implicit_dedup_even_with_identical_partition_count_id_and_offset() {
    let row = || {
        let mut p = reply(0, 4, 0);
        p["base_offset"] = json!(441);
        vec![send(0, -1, vec![batch(0, 4, 5)]), response(0, vec![p])]
    };
    let r = read(vec![[row(), row()].concat(), row()]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.retries, s.acknowledged_batches, s.acknowledged_records),
        (0, 3, 15)
    );
    assert_eq!(s.batches.len(), 3);
}

#[test]
fn cross_connection_retry_can_succeed_without_resolving_the_old_timeout() {
    let r = read(vec![
        vec![send(10, 1, vec![batch(5, 7, 5)]), timeout(10, 0)],
        vec![
            send(10, 1, vec![retry(batch(5, 7, 5), 0, 0)]),
            response(10, vec![reply(5, 7, 0)]),
        ],
    ]);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.batches.len(),
            s.acknowledged_batches,
            s.acknowledged_on_retry
        ),
        (1, 1, 1)
    );
    assert_eq!(s.requests[0].outcome, Outcome::TimedOut);
    assert_eq!(s.requests[0].response_event_index, None);
    assert_eq!(s.requests[1].outcome, Outcome::Acknowledged);
    assert_eq!((s.acknowledged_records, s.late_responses), (5, 0));
}

#[test]
fn broken_retry_links_do_not_create_new_roots_or_hide_known_errors() {
    for (b, why) in [
        (retry(batch(0, 2, 4), 0, 1), RetryIssue::NoRequest),
        (retry(batch(0, 2, 4), 0, 2), RetryIssue::NotEarlier),
        (retry(batch(0, 2, 4), 1, 0), RetryIssue::NotEarlier),
        (retry(batch(0, 3, 4), 0, 0), RetryIssue::NoPartition),
        (retry(batch(1, 2, 4), 0, 0), RetryIssue::NoPartition),
        (retry(batch(0, 2, 5), 0, 0), RetryIssue::ChangedCount),
    ] {
        let r = read(vec![vec![
            send(1, 1, vec![batch(0, 2, 4)]),
            response(1, vec![reply(0, 2, 7)]),
            send(2, 1, vec![b]),
            response(2, vec![reply(0, 2, 6)]),
        ]]);
        assert_eq!(r.assessment, Assessment::Gaps);
        let s = r.exchange_summary.unwrap();
        assert_eq!((s.batches.len(), s.retries, s.unlinked_retries), (1, 0, 1));
        assert_eq!(s.batches[0].errors, 1);
        assert_eq!(s.requests[1].partitions[0].retry_issue, Some(why));
        assert_eq!(s.requests[1].partitions[0].batch_index, None);
    }
}

#[test]
fn a_stale_fork_cannot_steal_the_chain_or_start_an_independent_one() {
    let b = || batch(0, 0, 4);
    let mut row = vec![send(0, 1, vec![b()]), response(0, vec![reply(0, 0, 7)])];
    for (id, at, code) in [(1, 0, 6), (2, 0, 0), (3, 4, 0), (4, 2, 0)] {
        row.push(send(id, 1, vec![retry(b(), 0, at)]));
        row.push(response(id, vec![reply(0, 0, code)]));
    }
    let r = read(vec![row]);
    assert_eq!(r.gap_connection_indexes, [0]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        s.requests[2].partitions[0].retry_issue,
        Some(RetryIssue::NotLatestAttempt)
    );
    assert_eq!(
        s.requests[3].partitions[0].retry_issue,
        Some(RetryIssue::UnresolvedParent)
    );
    assert_eq!(
        (s.retries, s.unlinked_retries, s.acknowledged_partitions),
        (2, 2, 3)
    );
    assert_eq!((s.acknowledged_batches, s.acknowledged_records), (1, 4));
    assert_eq!(
        s.batches[0]
            .attempts
            .iter()
            .map(|a| a.request_index)
            .collect::<Vec<_>>(),
        [0, 1, 4]
    );
}
