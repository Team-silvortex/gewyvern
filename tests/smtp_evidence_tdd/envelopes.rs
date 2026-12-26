use super::*;

#[test]
fn all_three_recipient_permutations_keep_each_decision_on_the_original_slot() {
    for pipelining in [false, true] {
        for a in [250, 251, 450, 550] {
            for b in [250, 251, 450, 550] {
                for c in [250, 251, 450, 550] {
                    let codes = [a, b, c];
                    let accepted = codes.iter().filter(|&&n| n < 400).count();
                    for end in [250, 451, 554] {
                        let mut events = vec![command("mail")];
                        if !pipelining {
                            events.push(reply(250));
                        }
                        for code in codes {
                            events.push(rcpt(9));
                            if !pipelining {
                                events.push(reply(code));
                            }
                        }
                        events.push(command("data"));
                        if pipelining {
                            events.push(reply(250));
                            events.extend(codes.map(reply));
                        }
                        if accepted == 0 {
                            events.push(reply(554));
                        } else {
                            events.extend([reply(354), command("end_of_data"), reply(end)]);
                        }
                        let r = run(events, pipelining);
                        assert_eq!(r.assessment, Assessment::Observed);
                        let s = r.exchange_summary.unwrap();
                        assert_eq!(s.rcpt_accepted, accepted);
                        assert_eq!(
                            s.rcpt_temporary_failures,
                            codes.iter().filter(|&&x| x == 450).count()
                        );
                        assert_eq!(
                            s.rcpt_permanent_failures,
                            codes.iter().filter(|&&x| x == 550).count()
                        );
                        assert_eq!(
                            s.partially_accepted,
                            usize::from((1..3).contains(&accepted))
                        );
                        assert_eq!(
                            s.submitted_recipients,
                            if end == 250 { accepted } else { 0 }
                        );
                        assert_eq!(s.all_rejected, usize::from(accepted == 0));
                        for (i, recipient) in s.transactions[0].recipients.iter().enumerate() {
                            assert_eq!(recipient.recipient_index, 9);
                            assert_eq!(recipient.smtp_code, Some(codes[i]));
                            assert_eq!(recipient.submitted, codes[i] < 400 && end == 250);
                            assert_eq!(
                                recipient.reply_event_index,
                                Some(if pipelining { 6 + i } else { 3 + 2 * i })
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_negative_before_ready_is_not_a_negative_after_the_dot() {
    for code in [421, 450, 499, 500, 550, 599] {
        let mut events = envelope();
        events.extend([command("data"), reply(code)]);
        let pre = run(events, false);
        let post = run(submitted(code), false);
        for r in [&pre, &post] {
            assert_eq!(r.assessment, Assessment::Observed);
            let s = r.exchange_summary.as_ref().unwrap();
            assert_eq!((s.rcpt_accepted, s.submitted_recipients), (1, 0));
        }
        let a = &pre.totals;
        let b = &post.totals;
        assert_eq!(
            (
                a.ready_for_body,
                a.final_temporary_failures,
                a.final_permanent_failures
            ),
            (0, 0, 0)
        );
        assert_eq!(
            (
                b.ready_for_body,
                b.data_temporary_failures,
                b.data_permanent_failures
            ),
            (1, 0, 0)
        );
        assert_eq!(
            (a.data_temporary_failures, b.final_temporary_failures),
            (usize::from(code < 500), usize::from(code < 500))
        );
        assert_eq!(
            (a.data_permanent_failures, b.final_permanent_failures),
            (usize::from(code >= 500), usize::from(code >= 500))
        );
    }
}

#[test]
fn rejected_sender_does_not_turn_pipelined_503s_into_bad_mailboxes() {
    for code in [450, 550] {
        let events = vec![
            command("mail"),
            rcpt(1),
            rcpt(2),
            command("data"),
            reply(code),
            reply(503),
            reply(503),
            reply(503),
        ];
        let r = run(events, true);
        assert_eq!(r.assessment, Assessment::Observed);
        let s = r.exchange_summary.unwrap();
        assert_eq!(
            (s.rcpt_blocked, s.rcpt_permanent_failures, s.all_rejected),
            (2, 0, 0)
        );
        assert_eq!(
            s.transactions[0].outcome,
            if code == 450 {
                Outcome::MailTemporaryFailure
            } else {
                Outcome::MailPermanentFailure
            }
        );
        assert_eq!(
            (s.mail_temporary_failures, s.mail_permanent_failures),
            (usize::from(code < 500), usize::from(code >= 500))
        );
    }
}

#[test]
fn no_rcpt_success_no_submission_even_when_data_is_drained() {
    for code in [250, 451, 550] {
        let r = run(
            vec![
                command("mail"),
                rcpt(0),
                rcpt(9),
                command("data"),
                reply(250),
                reply(450),
                reply(550),
                reply(354),
                command("end_of_data"),
                reply(code),
            ],
            true,
        );
        let s = r.exchange_summary.unwrap();
        assert_eq!(
            (s.all_rejected, s.submitted_recipients, r.totals.accepted),
            (1, 0, 0)
        );
        assert_eq!(r.totals.ready_for_body, 1);
        assert_eq!(
            r.assessment,
            if code == 250 {
                Assessment::Gaps
            } else {
                Assessment::Observed
            }
        );
        if code == 250 {
            assert!(
                links(&r.observations[0].events[8])
                    .issues
                    .contains(&Issue::NoAcceptedRecipient)
            );
        }
    }
}

#[test]
fn a_reset_requires_success_and_never_reuses_old_recipients() {
    let mut events = envelope();
    events.extend([command("rset"), reply(250)]);
    events.extend(submitted(250));
    let r = run(events, false);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.resets, s.recovered, s.submitted_recipients), (1, 1, 1));
    assert_eq!(s.transactions[0].outcome, Outcome::Reset);
    assert_eq!(s.transactions[0].reset_event_index, Some(4));
    assert_eq!(s.transactions[1].recovered_after_transaction_index, Some(0));
    let mut events = envelope();
    events.extend([
        command("rset"),
        reply(450),
        command("noop"),
        reply(250),
        command("data"),
        reply(354),
        command("end_of_data"),
        reply(250),
    ]);
    let r = run(events, false);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.resets,
            s.reset_failures,
            s.recovered,
            s.submitted_recipients
        ),
        (0, 1, 0, 1)
    );
    let mut events = envelope();
    events.extend([
        command("rset"),
        reply(250),
        command("data"),
        reply(354),
        command("end_of_data"),
        reply(250),
    ]);
    let r = run(events, false);
    assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 0));
}
