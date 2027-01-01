use super::*;
use gewyvern::evidence::mqtt::diagnose_with_client_completed;

#[test]
fn resume_prefixes_advance_only_at_the_matching_puback_and_pubcomp() {
    let input = fixture(RESUME);
    let rows = input["connections"].as_array().unwrap();
    for (i, row) in rows.iter().enumerate() {
        for j in 0..row["events"].as_array().unwrap().len() {
            let mut prefix = rows[..=i].to_vec();
            prefix[i]["events"].as_array_mut().unwrap().truncate(j + 1);
            let count = u64::from((i, j) >= (0, 2)) + u64::from((i, j) >= (2, 2));
            let report = diagnose_with_client_completed(&trace(prefix).to_string(), count).unwrap();
            assert_eq!(
                report.completion_check.unwrap().absolute_difference,
                0,
                "at {i}:{j}"
            );
            let s = report.exchange_summary.unwrap();
            assert_eq!(s.linked_resumptions, i);
            assert_eq!(s.publish_retries, usize::from((i, j) >= (1, 1)));
            assert_eq!(s.repeated_pubrel, usize::from((i, j) >= (2, 1)));
            let waiting = (i, j) == (0, 1) || ((0, 3)..(2, 2)).contains(&(i, j));
            assert_eq!(s.pending, usize::from(waiting));
            assert_eq!(report.assessment == Assessment::Gaps, waiting, "at {i}:{j}");
            assert_eq!(report.incomplete, None);
        }
    }
}

fn pos(connection_index: usize, event_index: usize) -> Position {
    Position {
        connection_index,
        event_index,
    }
}

#[test]
fn two_reconnections_continue_one_publish_and_one_release() {
    let r = diagnose(RESUME).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert!(r.gap_connection_indexes.is_empty());
    assert_eq!(r.totals.publishes_by_qos, [0, 1, 2]);
    assert_eq!(r.totals.dup_publishes, 1);
    assert_eq!(r.totals.publish_payload_bytes, 196616);
    assert_eq!(r.observations[1].resumed_from_connection_index, Some(0));
    assert_eq!(r.observations[2].resumed_from_connection_index, Some(1));
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.linked_resumptions, s.unlinked_resumptions), (2, 0));
    assert_eq!(
        (
            s.completed_qos1,
            s.completed_qos2,
            s.completed_across_connections
        ),
        (1, 1, 1)
    );
    assert_eq!(
        (s.publish_retries, s.repeated_pubrel, s.first_seen_dup),
        (1, 1, 0)
    );
    assert_eq!(s.transactions.len(), 2);
    let tx = &s.transactions[1];
    assert_eq!((tx.publisher, tx.qos, tx.packet_id), (Side::Broker, 2, 2));
    assert_eq!(tx.publish, pos(0, 3));
    assert_eq!(tx.pubrec, Some(pos(1, 2)));
    assert_eq!(tx.pubrel, Some(pos(1, 3)));
    assert_eq!(tx.completed_at, Some(pos(2, 2)));
    assert_eq!(tx.publish_retries, 1);
    for (i, j, rel) in [
        (0, 3, Relation::Started),
        (1, 1, Relation::PublishRetry),
        (1, 2, Relation::Progress),
        (1, 3, Relation::Progress),
        (2, 1, Relation::RepeatedPubrel),
        (2, 2, Relation::Completed),
    ] {
        let e = &r.observations[i].events[j];
        assert_eq!((e.transaction_index, e.relation), (Some(1), Some(rel)));
    }
}

#[test]
fn opposite_publishers_may_overlap_and_completed_ids_can_be_reused() {
    let r = diagnose(DUPLEX).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.transactions.len(), s.completed_qos1, s.completed_qos2),
        (3, 1, 2)
    );
    assert_eq!(s.repeated_pubrec, 1);
    assert_eq!(s.transactions[2].pubrec, Some(pos(0, 8)));
    for (j, index) in [
        (1, 0),
        (2, 1),
        (3, 1),
        (4, 0),
        (5, 1),
        (6, 2),
        (7, 1),
        (8, 2),
        (9, 2),
        (10, 2),
        (11, 2),
    ] {
        assert_eq!(r.observations[0].events[j].transaction_index, Some(index));
    }
    let zero = &r.observations[0].events[12];
    assert_eq!(zero.transaction_index, None);
    assert_eq!(zero.relation, Some(Relation::NoAckRequired));
}

#[test]
fn no_session_present_and_clean_connections_fence_old_releases() {
    for clean in [false, true] {
        let mut v = fixture(RESET);
        v["connections"][1]["clean_session"] = json!(clean);
        let r = read(&v);
        assert_eq!(r.assessment, Assessment::Gaps);
        assert_eq!(r.gap_connection_indexes, [0, 1]);
        assert_eq!(r.observations[1].events[1].transaction_index, None);
        let s = r.exchange_summary.unwrap();
        assert_eq!((s.reset, s.pending, s.unmatched_controls), (1, 0, 1));
        assert_eq!(s.transactions[0].state, State::SessionReset);
        assert_eq!(s.transactions[0].reset_at_connection_index, Some(1));
        assert_eq!(s.transactions[0].completed_at, None);
        assert_eq!(s.transactions[1].completed_at, Some(pos(1, 3)));
    }
    let mut v = fixture(RESUME);
    v["connections"][0]["clean_session"] = json!(true);
    let r = read(&v);
    assert_eq!(r.observations[1].resumed_from_connection_index, None);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.unlinked_resumptions, s.linked_resumptions, s.reset),
        (1, 1, 1)
    );
    assert_eq!((s.publish_retries, s.first_seen_dup), (0, 1));
}

#[test]
fn unknown_prior_duplicate_unrelated_control_and_wrong_stage_are_distinct_gaps() {
    let r = diagnose(UNRESOLVED).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.unlinked_resumptions, s.first_seen_dup, s.publish_retries),
        (1, 1, 0)
    );
    assert_eq!(
        (
            s.unmatched_controls,
            s.wrong_stage_controls,
            s.ambiguous_events
        ),
        (1, 1, 2)
    );
    assert_eq!((s.pending, s.ambiguous, s.completed_qos2), (1, 1, 0));
    assert_eq!(s.transactions[0].state, State::AwaitPubrel);
    assert_eq!(s.transactions[1].state, State::Ambiguous);
    for j in [2, 5, 6, 7] {
        assert_eq!(r.observations[0].events[j].transaction_index, None);
    }
}

#[test]
fn a_refusal_does_not_erase_pending_work_or_join_two_session_tags() {
    let mut refused = row(1, false, vec![]);
    refused["events"][0]["frame"]["return_code"] = json!(5);
    let r = read(&trace(vec![
        row(1, false, vec![publish("client", 1, 19, false)]),
        row(2, false, vec![publish("client", 1, 19, false)]),
        refused,
        row(1, true, vec![control("broker", "puback", 19)]),
        row(2, true, vec![control("broker", "puback", 19)]),
    ]));
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.totals.refused, 1);
    assert_eq!(r.observations[3].resumed_from_connection_index, Some(0));
    assert_eq!(r.observations[4].resumed_from_connection_index, Some(1));
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.transactions[0].completed_at, Some(pos(3, 1)));
    assert_eq!(s.transactions[1].completed_at, Some(pos(4, 1)));
    assert_eq!(s.completed_across_connections, 2);
}

#[test]
fn wrong_direction_wrong_stage_and_late_ack_do_not_consume_other_work() {
    let r = read(&trace(vec![row(
        1,
        false,
        vec![
            publish("client", 2, 5, false),
            control("client", "pubrec", 5),
            control("broker", "pubcomp", 5),
            control("broker", "puback", 5),
            control("broker", "pubrec", 5),
            control("broker", "pubrel", 5),
            control("client", "pubrel", 5),
            control("broker", "pubrec", 5),
            control("broker", "pubcomp", 5),
            control("broker", "pubcomp", 5),
        ],
    )]));
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.wrong_stage_controls,
            s.unmatched_controls,
            s.repeated_pubrec
        ),
        (2, 3, 1)
    );
    assert_eq!((s.completed_qos2, s.pending), (1, 0));
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(s.transactions[0].completed_at, Some(pos(0, 9)));
    for i in [2, 3, 4, 6, 10] {
        assert_eq!(r.observations[0].events[i].transaction_index, None);
    }
}

#[test]
fn a_conflict_quarantines_only_one_publisher_and_id_until_reset() {
    for (key, value) in [
        ("qos", json!(2)),
        ("retain", json!(true)),
        ("dup", json!(false)),
        ("payload_bytes", json!(11)),
    ] {
        let mut conflict = publish("client", 1, 7, true);
        conflict["frame"][key] = value;
        let r = read(&trace(vec![
            row(
                1,
                false,
                vec![
                    publish("client", 1, 7, false),
                    conflict,
                    publish("broker", 1, 7, false),
                    control("client", "puback", 7),
                ],
            ),
            row(1, true, vec![control("broker", "puback", 7)]),
            row(
                1,
                false,
                vec![
                    publish("client", 1, 7, false),
                    control("broker", "puback", 7),
                ],
            ),
        ]));
        let s = r.exchange_summary.unwrap();
        assert_eq!(
            (s.completed_qos1, s.ambiguous, s.publish_retries),
            (2, 1, 0)
        );
        assert_eq!(s.transactions[0].completed_at, None);
        assert_eq!(s.transactions[2].completed_at, Some(pos(2, 2)));
        assert_eq!(r.gap_connection_indexes, [0, 1]);
    }
}

#[test]
fn a_duplicate_after_release_or_completion_is_not_an_early_publish_retry() {
    for done in [false, true] {
        let mut events = vec![
            publish("client", 2, 2, false),
            control("broker", "pubrec", 2),
            control("client", "pubrel", 2),
        ];
        if done {
            events.push(control("broker", "pubcomp", 2));
        }
        events.extend([
            publish("client", 2, 2, true),
            control("broker", "pubcomp", 2),
        ]);
        let r = read(&trace(vec![row(1, false, events)]));
        let s = r.exchange_summary.unwrap();
        assert_eq!(s.publish_retries, 0);
        assert_eq!(s.completed_qos2, usize::from(done));
        assert_eq!(s.ambiguous, usize::from(!done));
        assert_eq!(s.first_seen_dup, usize::from(done));
        assert_eq!(r.assessment, Assessment::Gaps);
    }
}

#[test]
fn reset_fences_both_publishers_before_either_reuses_the_same_id() {
    let id = u16::MAX;
    let report = read(&trace(vec![
        row(
            1,
            false,
            vec![
                publish("client", 1, id, false),
                publish("broker", 1, id, false),
            ],
        ),
        row(2, false, vec![publish("client", 1, id, false)]),
        row(
            1,
            false,
            vec![
                control("broker", "puback", id),
                control("client", "puback", id),
                publish("broker", 1, id, false),
                publish("client", 1, id, false),
                control("broker", "puback", id),
                control("client", "puback", id),
            ],
        ),
        row(2, true, vec![control("broker", "puback", id)]),
    ]));
    assert_eq!(report.gap_connection_indexes, [0, 2]);
    let summary = report.exchange_summary.unwrap();
    assert_eq!(
        (summary.reset, summary.pending, summary.unmatched_controls),
        (2, 0, 2)
    );
    assert_eq!(
        (summary.completed_qos1, summary.completed_across_connections),
        (3, 1)
    );
    for tx in &summary.transactions[..2] {
        assert_eq!(tx.state, State::SessionReset);
        assert_eq!(tx.reset_at_connection_index, Some(2));
        assert_eq!(tx.completed_at, None);
    }
    for event in &report.observations[2].events[1..3] {
        assert_eq!(event.relation, Some(Relation::Unmatched));
        assert_eq!(event.transaction_index, None);
    }
    assert_eq!(summary.transactions[2].completed_at, Some(pos(3, 1)));
    assert_eq!(summary.transactions[3].completed_at, Some(pos(2, 6)));
    assert_eq!(summary.transactions[4].completed_at, Some(pos(2, 5)));
}
