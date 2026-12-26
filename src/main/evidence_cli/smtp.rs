use gewyvern::evidence::smtp::{Event, Issue, Report};

pub(super) const HELP: &str = "gewyvern evidence smtp --report REPORT.json [--json]
  Read a capture-smtp v1 DATA report, or an independent smtp_exchange_trace v1
  for MAIL, per-RCPT decisions, post-dot confirmation and recovery.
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
        for (index, tx) in s.transactions.iter().enumerate().take(5) {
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
            println!();
            for r in tx.recipients.iter().take(4) {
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
    } else {
        println!("  DATA-only capture: no envelope or per-RCPT evidence.");
        if let Some(c) = &report.counters
            && c != &Default::default()
        {
            println!(
                "  Capture gaps: unanchored={}, missing cookie={}, admission failures={}, invalid packets={}",
                c.unanchored_payload_packets,
                c.missing_cookie,
                c.admission_failures,
                c.invalid_packets
            );
        }
    }
    for &i in report.gap_connection_indexes.iter().take(5) {
        let row = &report.observations[i];
        println!("  connections[{i}]: {}", row.outcome);
        let issues = row.events.iter().filter_map(|e| match e {
            Event::Exchange {
                event_index, links, ..
            } if !links.issues.is_empty() => Some((event_index, &links.issues)),
            _ => None,
        });
        for (j, reasons) in issues.take(4) {
            for &reason in reasons {
                println!("    events[{j}]: {}", explain_issue(reason));
            }
        }
    }
    println!(
        "  354 is permission only. Acceptance is not mailbox delivery. Use --json for all links."
    );
}
