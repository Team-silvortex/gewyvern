use super::*;

#[test]
fn the_previous_dot_and_next_mail_can_share_a_pipeline() {
    let r = read(sample!("recovery"));
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        s.transactions.iter().map(|t| t.outcome).collect::<Vec<_>>(),
        [
            Outcome::DataPermanentFailure,
            Outcome::FinalTemporaryFailure,
            Outcome::Accepted
        ]
    );
    assert_eq!((s.resets, s.recovered, s.submitted_recipients), (1, 1, 1));
    assert_eq!(s.transactions[1].final_reply_event_index, Some(20));
    assert_eq!(s.transactions[2].mail_reply_event_index, Some(21));
    assert_eq!(s.transactions[2].recovered_after_transaction_index, Some(1));
    assert_eq!(s.transactions[2].recipients.len(), 1);
    let mut input = fixture(sample!("recovery"));
    input["connections"][0]["pipelining"] = json!(false);
    let r = read(&input.to_string());
    assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 0));
}

#[test]
fn explicit_rset_or_quit_can_end_the_envelope_but_noop_cannot() {
    for (name, code, state) in [
        ("rset", 250, Outcome::Reset),
        ("quit", 221, Outcome::Aborted),
        ("noop", 250, Outcome::Incomplete),
    ] {
        let mut events = envelope();
        events.extend([command(name), reply(code)]);
        let r = run(events, false);
        assert_eq!(
            r.assessment,
            if name == "noop" {
                Assessment::Gaps
            } else {
                Assessment::Observed
            }
        );
        assert_eq!(r.exchange_summary.unwrap().transactions[0].outcome, state);
    }
    let r = run(
        vec![
            command("mail"),
            reply(250),
            rcpt(1),
            reply(550),
            command("rset"),
            reply(250),
        ],
        false,
    );
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(
        r.exchange_summary.unwrap().transactions[0].outcome,
        Outcome::AllRecipientsRejected
    );
}

#[test]
fn never_treat_an_early_or_unrelated_250_as_the_final() {
    for tail in [
        vec![reply(250), command("end_of_data")],
        vec![reply(250), command("end_of_data"), reply(250)],
        vec![command("noop"), reply(250)],
        vec![command("end_of_data"), command("rset"), reply(250)],
        vec![command("end_of_data"), command("noop"), reply(250)],
        vec![command("end_of_data"), anchored(250, 4)],
        vec![command("end_of_data"), reply(354)],
        vec![command("end_of_data"), reply(251)],
        vec![command("end_of_data"), command("disconnect"), reply(250)],
    ] {
        let mut events = ready();
        events.extend(tail);
        let r = run(events, false);
        assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 0));
    }
}

#[test]
fn stale_reply_is_not_a_second_submission_and_does_not_consume_a_later_anchor() {
    let mut events = submitted(250);
    events.extend(ready());
    events.extend([command("end_of_data"), anchored(250, 6), anchored(550, 14)]);
    let r = run(events, false);
    assert_eq!(
        (
            r.assessment,
            r.totals.accepted,
            r.totals.final_permanent_failures
        ),
        (Assessment::Gaps, 1, 1)
    );
    let row = &r.observations[0].events;
    assert_eq!(links(&row[15]).issues, [Issue::ReplyMismatch]);
    assert_eq!(links(&row[15]).transaction_index, None);
    assert_eq!(links(&row[16]).transaction_index, Some(1));
}

#[test]
fn truncated_pipeline_requires_an_anchor_to_keep_the_previous_final() {
    for (response, accepted) in [
        (reply(250), 0),
        (anchored(250, 6), 1),
        (anchored(250, 7), 0),
    ] {
        let mut events = ready();
        events.extend([command("end_of_data"), command("mail"), response]);
        let r = run(events, true);
        assert_eq!(
            (r.assessment, r.totals.accepted),
            (Assessment::Gaps, accepted)
        );
    }
    let r = run(
        vec![
            command("mail"),
            rcpt(1),
            rcpt(2),
            command("data"),
            anchored(250, 0),
            anchored(250, 2),
            anchored(354, 3),
            command("end_of_data"),
            reply(250),
        ],
        true,
    );
    assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 0));
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.rcpt_unknown, s.rcpt_accepted, s.submitted_recipients),
        (1, 1, 0)
    );
}

#[test]
fn a_missing_final_can_be_followed_by_an_independently_witnessed_reset() {
    let mut events = ready();
    events.extend([command("end_of_data"), command("rset"), anchored(250, 7)]);
    events.extend(submitted(250));
    let r = run(events, false);
    assert_eq!(
        (
            r.assessment,
            r.totals.awaiting_final_reply,
            r.totals.accepted
        ),
        (Assessment::Gaps, 1, 1)
    );
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.resets, s.recovered, s.submitted_recipients), (1, 0, 1));
}

#[test]
fn closing_is_terminal_and_neither_alias_nor_recovery_crosses_connections() {
    for mut failed in [
        submitted(421),
        vec![command("quit"), reply(221)],
        vec![command("disconnect")],
    ] {
        failed.extend(submitted(250));
        let mut doc = trace(failed, false);
        doc["connections"]
            .as_array_mut()
            .unwrap()
            .push(json!({"events":submitted(250)}));
        let r = read(&doc.to_string());
        assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 1));
        assert_eq!(r.gap_connection_indexes, [0]);
        let s = r.exchange_summary.unwrap();
        assert_eq!((s.recovered, s.submitted_recipients), (0, 1));
        assert_eq!(s.transactions.last().unwrap().connection_index, 1);
    }
}

#[test]
fn gaps_do_not_erase_completed_submissions_or_promote_pending_ones() {
    let r = read(sample!("gaps"));
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1, 2, 3, 4]);
    assert_eq!(
        (
            r.totals.ready_for_body,
            r.totals.accepted,
            r.totals.awaiting_body_end,
            r.totals.awaiting_final_reply
        ),
        (6, 1, 1, 3)
    );
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.transactions.len(), s.submitted_recipients, s.recovered),
        (6, 1, 0)
    );
}

#[test]
fn command_shaped_body_lines_cannot_reopen_the_envelope_even_with_a_reply_index() {
    let mut events = ready();
    events.extend([
        command("mail"),
        anchored(250, 6),
        rcpt(3),
        reply(250),
        command("data"),
        reply(354),
        command("end_of_data"),
        reply(250),
    ]);
    let r = run(events, false);
    assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 0));
}

#[test]
fn single_observation_loss_cannot_silently_promote_a_recipient() {
    let doc = fixture(sample!("partial"));
    let events = doc["connections"][0]["events"].as_array().unwrap();
    for omitted in 0..12 {
        let mut incomplete = events.clone();
        incomplete.remove(omitted);
        let r = run(incomplete, true);
        assert_eq!(
            (r.assessment, r.totals.accepted),
            (Assessment::Gaps, 0),
            "missing event {omitted}"
        );
    }
}

#[test]
fn no_mail_in_a_row_is_distinct_from_success() {
    for events in [vec![], vec![command("noop"), reply(250)]] {
        let r = run(events, false);
        assert_eq!(r.assessment, Assessment::NoObservations);
        assert_eq!(r.observations[0].outcome, "empty");
    }
}

#[test]
fn missing_or_invalid_reset_reply_cannot_carry_the_old_envelope_into_data() {
    for code in [None, Some(251), Some(354)] {
        let mut events = envelope();
        events.extend([command("rset"), command("data")]);
        if let Some(code) = code {
            events.push(reply(code));
        }
        events.extend([anchored(354, 5), command("end_of_data"), reply(250)]);
        let r = run(events, true);
        assert_eq!(
            (r.assessment, r.totals.accepted),
            (Assessment::Gaps, 0),
            "{code:?}"
        );
        let s = r.exchange_summary.unwrap();
        assert_eq!((s.reset_unknown, s.submitted_recipients), (1, 0));
        assert_eq!(s.transactions[0].outcome, Outcome::Ambiguous);
    }
}

#[test]
fn rcpt_must_be_a_known_decision_not_just_any_positive_code() {
    for code in [220, 252, 299, 354] {
        let mut events = envelope();
        events.extend([
            rcpt(2),
            reply(code),
            command("data"),
            reply(354),
            command("end_of_data"),
            reply(250),
        ]);
        let r = run(events, false);
        assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 0));
        let s = r.exchange_summary.unwrap();
        assert_eq!(
            (s.rcpt_accepted, s.rcpt_unknown, s.submitted_recipients),
            (1, 1, 0)
        );
    }
}

#[test]
fn a_contradictory_reference_invalidates_only_unconfirmed_pipeline_links() {
    let mut events = ready();
    // Both the untagged 250 and the explicitly tagged 451 could be the
    // previous final. A witnessed next MAIL must still work independently.
    events.extend([
        command("end_of_data"),
        command("mail"),
        reply(250),
        anchored(451, 6),
        anchored(250, 7),
    ]);
    events.extend([
        rcpt(9),
        reply(250),
        command("data"),
        reply(354),
        command("end_of_data"),
        reply(250),
    ]);
    let r = run(events, true);
    assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 1));
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.submitted_recipients, 1);
    assert_eq!(s.transactions[0].final_reply_event_index, None);
    assert_eq!(s.transactions[1].outcome, Outcome::Accepted);
    assert_eq!(s.transactions[1].recovered_after_transaction_index, None);
}
