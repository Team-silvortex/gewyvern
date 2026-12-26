use super::*;

#[test]
fn later_success_and_later_status_are_independent_after_chained_errors() {
    let r = diagnose(RECOVERY).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.errors_after_more, s.multi_result_set_commands), (2, 0));
    assert_eq!(
        (
            s.errors_with_next_status,
            r.totals.errors_with_later_success
        ),
        (4, 4)
    );
    assert_eq!((r.totals.rows, r.totals.result_sets), (2, 1));
    let row = &r.observations[0];
    let totals = json!(r.totals);
    for name in [
        "auth_ok",
        "authentication_errors",
        "null_rows",
        "empty_rows",
    ] {
        assert!(totals.get(name).is_none());
    }
    for (e, request, part) in [(0, 6, 1), (1, 15, 0)] {
        let link = &row.links.errors[e];
        let position = link.position.unwrap();
        assert_eq!(
            (position.request_index, position.part_index),
            (request, part)
        );
        assert_eq!(json!(link)["part_index"], part);
    }
    let x = row.exchange.as_ref().unwrap();
    let failed = &x.commands[3];
    assert_eq!(failed.outcome, Outcome::Error);
    assert_eq!(failed.end_index, Some(14));
    assert_eq!(failed.prepare_index, Some(4));
    assert_eq!(failed.parts[0].status.unwrap().event_index, 10);
    assert_eq!(failed.parts[1].rows, 1);
    assert_eq!(failed.parts[1].terminator, Some(Terminator::Error));
    assert_eq!(failed.parts[1].status, None);
    assert_eq!(x.commands[4].prepare_index, Some(4));
    assert_eq!(x.commands[7].prepare_index, Some(18));
    for (error, i) in row.links.errors.iter().zip([14, 16]) {
        assert_eq!(error.event_index, i);
        let prev = error.previous_status.unwrap();
        assert!(prev.more_results && prev.in_trans && prev.autocommit);
        assert_eq!(prev.event_index, 10);
        assert_eq!(error.next_success_index, Some(19));
        assert_eq!(error.next_status.unwrap().event_index, 21);
        assert!(error.next_status.unwrap().in_trans);
    }
    let other = &r.observations[1].links;
    assert_eq!(other.errors[0].previous_status, None);
    assert_eq!(other.errors[0].next_status.unwrap().event_index, 3);
    assert!(other.errors[0].next_status.unwrap().more_results);
    assert_eq!(other.errors[0].next_success_index, Some(6));
    assert_eq!(other.errors[1].previous_status, other.errors[0].next_status);
    assert_eq!(other.errors[1].next_success_index, Some(6));
}

#[test]
fn an_error_ends_the_command_without_supplying_status_or_proving_recovery() {
    let mut input = fixture(RECOVERY);
    input["connections"].as_array_mut().unwrap().truncate(1);
    for stop in (15..=22).rev() {
        input["connections"][0]["events"]
            .as_array_mut()
            .unwrap()
            .truncate(stop);
        let r = read(&input);
        let links = &r.observations[0].links;
        assert_eq!(
            links.last_observed_status.unwrap().event_index,
            if stop >= 22 { 21 } else { 10 }
        );
        assert_eq!(
            r.assessment,
            if [16, 19, 21].contains(&stop) {
                Assessment::Gaps
            } else {
                Assessment::Observed
            }
        );
        for error in &links.errors {
            assert_eq!(error.next_success_index, (stop >= 20).then_some(19));
            assert_eq!(
                error.next_status.map(|s| s.event_index),
                (stop >= 22).then_some(21)
            );
        }
    }
}

#[test]
fn flags_are_independent_samples_and_only_change_within_a_connection() {
    for initial in 0u16..4 {
        for final_flags in 0u16..4 {
            let v = trace(
                true,
                json!([
                    {"type":"query"},{"type":"ok","status_flags":initial},
                    {"type":"query"},{"type":"error","errno":1,"sqlstate_bucket":"other"},
                    {"type":"query"},{"type":"ok","status_flags":final_flags | 0x4000}
                ]),
            );
            let r = read(&v);
            let s = r.exchange_summary.unwrap();
            assert_eq!(s.status_samples, 2);
            assert_eq!(
                s.entered_transaction,
                usize::from(initial & 1 == 0 && final_flags & 1 != 0)
            );
            assert_eq!(
                s.left_transaction,
                usize::from(initial & 1 != 0 && final_flags & 1 == 0)
            );
            assert_eq!(
                s.autocommit_changes,
                usize::from((initial ^ final_flags) & 2 != 0)
            );
            let e = &r.observations[0].links.errors[0];
            let (a, b) = (e.previous_status.unwrap(), e.next_status.unwrap());
            assert_eq!(
                (a.in_trans, a.autocommit),
                (initial & 1 != 0, initial & 2 != 0)
            );
            assert_eq!(
                (b.in_trans, b.autocommit),
                (final_flags & 1 != 0, final_flags & 2 != 0)
            );
            assert_eq!((a.event_index, b.event_index), (1, 5));
        }
    }
}

#[test]
fn errors_do_not_cross_connections_or_invent_success_for_reset_and_close() {
    let mut v = trace(
        true,
        json!([
            {"type":"stmt_prepare"},{"type":"prepare_ok","statement_id":29,"parameters":1,"columns":0},
            {"type":"parameter_def"},
            {"type":"stmt_reset","statement_id":29},
            {"type":"error","errno":1,"sqlstate_bucket":"other"},
            {"type":"stmt_send_long_data","statement_id":29,"parameter":0},
            {"type":"stmt_close","statement_id":29}
        ]),
    );
    v["connections"].as_array_mut().unwrap().push(json!({
        "deprecate_eof":false, "events":[{"type":"query"},{"type":"ok","status_flags":2}]
    }));
    let r = read(&v);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.totals.errors_with_later_success, 0);
    let e = &r.observations[0].links.errors[0];
    assert_eq!(e.event_index, 4);
    assert_eq!(
        (e.previous_status, e.next_status, e.next_success_index),
        (None, None, None)
    );
    assert_eq!(
        r.observations[0].exchange.as_ref().unwrap().commands[1].outcome,
        Outcome::Error
    );
}
