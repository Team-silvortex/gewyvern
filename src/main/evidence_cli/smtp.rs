use gewyvern::evidence::smtp::{
    Event, Issue, MessageAcceptanceCheck, MessageAcceptanceReport, Outcome, Phase, Report,
};

pub(super) const HELP: &str = "gewyvern evidence smtp --report REPORT.json [--client-completed N] [--client-accepted-messages N] [--json | --review-json]
  Read a capture-smtp v1 DATA report, or an independent smtp_exchange_trace v1
  for MAIL, per-RCPT decisions, post-dot confirmation and recovery.
  --client-completed N: DATA refusals plus linked post-dot results.
  --client-accepted-messages N: confirmed post-dot 250s, not RCPTs.
  Both sources support either or both counts. A difference is not a loss count.
  354 is not acceptance; final 250 is not mailbox delivery. No addresses,
  message content, network, capture, runtime configuration or state writes.
  Exit 0: observed, including explicit rejection; 3: gaps or no observations; 2: input error.";

pub(super) const EXPECTED: &str = "expected a capture-smtp report or smtp_exchange_trace v1";
pub(super) const EVENT_ERROR: &str = "check SMTP phase, code and reply order";

fn explain_issue(issue: Issue) -> &'static str {
    match issue {
        Issue::MissingReply => "missing command reply",
        Issue::UnmatchedReply => "no outstanding command",
        Issue::ReplyMismatch => "reply reference does not match a pending command",
        Issue::AmbiguousTurn => "ambiguous command/reply order",
        Issue::CommandInBody => "command before the body terminator",
        Issue::UnexpectedReply => "reply not valid at this stage",
        Issue::AfterClose => "event after connection close",
        Issue::MissingMail => "no active MAIL",
        Issue::UnknownReset => "unknown RSET result; previous envelope not reused",
        Issue::NoAcceptedRecipient => "no accepted RCPT; no submission established",
        Issue::MissingData => "no preceding DATA/354",
        Issue::MissingBodyEnd => "missing body terminator",
        Issue::MissingFinalReply => "missing post-dot confirmation",
        Issue::IncompleteEnvelope => "envelope left open",
    }
}

pub(super) fn render(report: &Report) {
    render_report(report, None);
}

pub(super) fn observed_secondary(checked: &MessageAcceptanceReport) -> u64 {
    checked.message_acceptance_check.observed_accepted_messages
}

pub(super) fn render_checked(checked: &MessageAcceptanceReport) {
    render_report(&checked.report, Some(&checked.message_acceptance_check));
}

fn render_report(report: &Report, accepted: Option<&MessageAcceptanceCheck>) {
    let assessment = super::verdict(&report.assessment, "no observations", "gaps");
    let t = &report.totals;
    println!(
        "SMTP evidence: {assessment} ({}; connections: {})",
        report.source_kind, report.connections
    );
    println!(
        "  DATA: ready (354)={}, refused 4xx={} 5xx={}",
        t.ready_for_body, t.data_temporary_failures, t.data_permanent_failures
    );
    println!(
        "  Post-dot: accepted (250)={}, refused 4xx={} 5xx={}",
        t.accepted, t.final_temporary_failures, t.final_permanent_failures
    );
    println!(
        "  Awaiting body end={}, awaiting final reply={}",
        t.awaiting_body_end, t.awaiting_final_reply
    );
    if let Some(check) = &report.completion_check {
        super::comparison(
            check,
            "DATA refusals plus post-dot results, including failures",
        );
    }
    if let Some(check) = accepted {
        let detail = super::preview::count_detail(&check.relation, check.absolute_difference);
        println!(
            "  Acceptance comparison: {} client vs {} observed messages accepted by this server (post-dot 250, not RCPT slots); {detail}.",
            check.client_accepted_messages, check.observed_accepted_messages
        );
    }
    if t.awaiting_body_end + t.awaiting_final_reply > 0 {
        println!(
            "  An unfinished DATA turn leaves acceptance unknown. It does not establish rejection or packet loss."
        );
    }
    if let Some(s) = &report.exchange_summary {
        println!(
            "  MAIL refused: 4xx={}, 5xx={}",
            s.mail_temporary_failures, s.mail_permanent_failures
        );
        println!(
            "  RCPT: accepted={}, 4xx={}, 5xx={}, blocked={}, unknown={}, submitted={}",
            s.rcpt_accepted,
            s.rcpt_temporary_failures,
            s.rcpt_permanent_failures,
            s.rcpt_blocked,
            s.rcpt_unknown,
            s.submitted_recipients
        );
        println!(
            "  Transactions={}, mixed RCPT={}, all refused={}, resets={}, failed resets={}, unknown resets={}, recovered={}",
            s.transactions.len(),
            s.partially_accepted,
            s.all_rejected,
            s.resets,
            s.reset_failures,
            s.reset_unknown,
            s.recovered
        );
        for (index, tx) in
            super::preview::varied(s.transactions.iter().enumerate(), [5], |(_, tx)| {
                (
                    0,
                    (tx.outcome, tx.recovered_after_transaction_index.is_some()),
                )
            })
        {
            print!(
                "  transaction[{index}] connections[{}].events[{}]: {:?}",
                tx.connection_index, tx.mail_event_index, tx.outcome
            );
            if let Some(code) = tx.mail_code {
                print!(" MAIL={code}");
            }
            if let Some(code) = tx.data_code {
                print!(" DATA={code}");
            }
            if let Some(code) = tx.final_code {
                print!(" final={code}");
            }
            if let Some(j) = tx.final_reply_event_index {
                print!(" at events[{j}]");
            }
            if let Some(prior) = tx.recovered_after_transaction_index {
                print!(" after transaction[{prior}]");
            }
            if tx.final_code == Some(250) && tx.outcome != Outcome::Accepted {
                print!("; not counted as acceptance");
            }
            println!();
            for r in super::preview::varied(&tx.recipients, [4], |r| (0, (r.outcome, r.submitted)))
            {
                print!(
                    "    RCPT[{}] events[{}] {:?}",
                    r.recipient_index, r.command_event_index, r.outcome
                );
                if let Some(code) = r.smtp_code {
                    print!(" code={code}");
                }
                if let Some(j) = r.reply_event_index {
                    print!(" at events[{j}]");
                }
                println!(" submitted={}", r.submitted);
            }
        }
        let issues = report
            .gap_connection_indexes
            .iter()
            .flat_map(|&i| {
                report.observations[i]
                    .events
                    .iter()
                    .filter_map(move |e| match e {
                        Event::Exchange {
                            event_index, links, ..
                        } => Some((i, event_index, &links.issues)),
                        _ => None,
                    })
            })
            .flat_map(|(i, j, reasons)| reasons.iter().map(move |&why| (i, j, why)));
        for (i, j, why) in super::preview::varied(issues, [8], |&(_, _, why)| (0, why)) {
            println!(
                "  Gap: connections[{i}].events[{j}]: {}",
                explain_issue(why)
            );
        }
    } else {
        println!("  DATA-only capture: no envelope or per-RCPT evidence.");
        super::preview::framed_gaps(report);
        let turns = report.observations.iter().enumerate().flat_map(|(i, row)| {
            row.events.iter().filter_map(move |e| match e {
                Event::Captured { event_index, turn } => Some((i, event_index, turn)),
                _ => None,
            })
        });
        for (i, j, turn) in super::preview::varied(turns, [6], |(_, _, turn)| {
            (0, (turn.phase, turn.smtp_code / 100))
        }) {
            let phase = match turn.phase {
                Phase::DataCommand => "DATA",
                Phase::EndOfData => "post-dot",
            };
            println!(
                "  connections[{i}].events[{j}]: {phase} {} ({})",
                turn.smtp_code, turn.result
            );
        }
    }
    println!(
        "  354 is permission only. Acceptance is not mailbox delivery. Use --json for all links."
    );
}
