use super::*;

#[test]
fn two_outstanding_syncs_consume_distinct_ready_boundaries_after_error() {
    let r = diagnose(RECOVERY).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert!(r.counters.is_none() && r.incomplete.is_none());
    let summary = r.exchange_summary.unwrap();
    assert_eq!((summary.cycles, summary.open_cycles), (7, 0));
    assert_eq!((summary.syncs, summary.syncs_with_ready), (5, 5));
    assert_eq!(summary.errors_with_sync_and_ready, 3);
    assert_eq!(summary.inferred_skipped, 2);
    let row = &r.observations[0];
    let cycles = row.cycles.as_ref().unwrap();
    let first = &cycles[0];
    assert_eq!(first.sync_index, Some(6));
    assert_eq!(first.error_stage, Some(Kind::Execute));
    assert_eq!(first.error_index, Some(11));
    assert_eq!(first.ready.unwrap().event_index, 13);
    assert_eq!(first.ready.unwrap().state, State::E);
    assert_eq!(first.status, Status::ErrorReady);
    assert_eq!(first.operations[2].disposition, Disposition::Error);
    for op in &first.operations[3..] {
        assert_eq!(op.disposition, Disposition::InferredSkipped);
        assert!(op.terminal_index.is_none());
    }
    assert_eq!(cycles[1].previous_ready, first.ready);
    assert_eq!(cycles[1].sync_index, Some(8));
    assert_eq!(cycles[1].error_index, Some(14));
    assert_eq!(cycles[1].ready.unwrap().event_index, 15);
    assert_eq!(cycles[2].mode, Mode::Simple);
    assert_eq!(cycles[2].sync_index, None);
    let span = &row.links.failed_intervals[0];
    assert_eq!(
        (span.first_failed_ready_index, span.last_failed_ready_index),
        (13, 15)
    );
    assert_eq!(span.left_at.unwrap().state, State::T);
    assert_eq!(span.left_at.unwrap().event_index, 18);
    assert_eq!(row.links.last_ready.unwrap().state, State::I);
    assert_eq!(r.totals.failed_intervals, 1);
    assert_eq!(r.totals.left_failed_state, 1);
}

#[test]
fn failure_during_sync_does_not_consume_the_next_group() {
    let r = diagnose(RECOVERY).unwrap();
    let cycles = r.observations[1].cycles.as_ref().unwrap();
    assert_eq!(cycles.len(), 2);
    assert_eq!(cycles[0].error_stage, Some(Kind::Sync));
    assert_eq!(cycles[0].operations[0].disposition, Disposition::Completed);
    assert_eq!(cycles[0].ready.unwrap().event_index, 7);
    assert_eq!(cycles[1].status, Status::Ready);
    assert_eq!(cycles[1].operations[0].terminal_index, Some(8));
    assert_eq!(cycles[1].ready.unwrap().event_index, 9);
}

#[test]
fn every_trace_prefix_retains_only_ready_and_recovery_boundaries_already_seen() {
    use gewyvern::evidence::postgres::diagnose_with_client_completed;

    for fixture_text in [RECOVERY, EXTENDED, PENDING] {
        let input = fixture(fixture_text);
        for row in input["connections"].as_array().unwrap() {
            let all = row["events"].as_array().unwrap();
            for n in 0..=all.len() {
                let mut prefix = trace("");
                prefix["connections"][0]["events"] = json!(all[..n]);
                let count = |kind| all[..n].iter().filter(|e| e["type"] == kind).count();
                let closed = count("ready").saturating_sub(1) as u64;
                let r = diagnose_with_client_completed(&prefix.to_string(), closed).unwrap();
                assert_eq!(
                    r.completion_check.as_ref().unwrap().observed_completed,
                    closed
                );
                let cycles = r.observations[0].cycles.as_ref().unwrap();
                let ready = cycles.iter().filter(|g| g.ready.is_some()).count();
                assert_eq!(ready as u64, closed);
                assert_eq!(r.exchange_summary.as_ref().unwrap().syncs, count("sync"));
                for (i, cycle) in cycles.iter().enumerate() {
                    if i != 0 {
                        assert_eq!(cycle.previous_ready, cycles[i - 1].ready);
                    }
                    if cycle.ready.is_none() {
                        assert!(
                            !cycle
                                .operations
                                .iter()
                                .any(|op| op.disposition == Disposition::InferredSkipped)
                        );
                    }
                }
                assert_eq!(r.totals.errors, count("error_response"));
                assert_eq!(r.totals.notifications, count("notification_response"));
                assert_eq!(r.totals.data_rows, count("data_row"));
            }
        }
    }
}

#[test]
fn distinguish_no_sync_no_ready_and_an_open_failed_transaction() {
    let r = diagnose(PENDING).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    let summary = r.exchange_summary.unwrap();
    assert_eq!(
        (summary.errors_without_sync, summary.errors_awaiting_ready),
        (1, 1)
    );
    assert_eq!(summary.inferred_skipped, 0);
    let first = &r.observations[0].cycles.as_ref().unwrap()[0];
    assert_eq!(first.status, Status::ErrorAwaitingSync);
    assert_eq!(
        first.operations[1].disposition,
        Disposition::UnansweredAfterError
    );
    let second = &r.observations[1].cycles.as_ref().unwrap()[0];
    assert_eq!(second.status, Status::ErrorAwaitingReady);
    let mut v = trace("T parse bind flush error sync E");
    let r = read(&v);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.exchange_summary.unwrap().errors_with_sync_and_ready, 1);
    assert_eq!(r.totals.left_failed_state, 0);
    v["connections"][0]["events"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!({"type":"query"}),
            json!({"type":"command_complete"}),
            json!({"type":"ready","state":"I"}),
        ]);
    let r = read(&v);
    assert_eq!(r.totals.left_failed_state, 1);
    assert_eq!(
        r.observations[0].links.failed_intervals[0]
            .left_at
            .unwrap()
            .state,
        State::I
    );
}
