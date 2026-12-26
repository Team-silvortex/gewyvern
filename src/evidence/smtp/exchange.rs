use super::super::framed::ordered::Wire;
use super::input::Trace;
use super::policy::{Flow, Policy, Stage};
use super::{
    Counts, Event, ExchangeSummary, Frame, InputError, Issue, KIND, Links, Observation, Recipient,
    Report, TRACE, Transaction, turns,
};

pub(super) fn diagnose(rows: Vec<Trace>, policy: &Policy) -> Result<Report, InputError> {
    Report::trace(
        KIND,
        TRACE,
        rows,
        |i, row, totals, summary| observe(i, row, totals, summary, policy),
        |_, summary| {
            summary.summarize(policy);
            summary.transactions.len()
        },
    )
}

fn observe(
    connection: usize,
    row: Trace,
    totals: &mut Counts,
    summary: &mut ExchangeSummary,
    policy: &Policy,
) -> Result<Observation, InputError> {
    let mut links = turns::pair(&row, connection, policy)?;
    let first = summary.transactions.len();
    let mut session = Session {
        policy,
        connection,
        active: None,
        summary,
        totals,
    };
    for (i, &frame) in row.events.iter().enumerate() {
        if links[i]
            .issues
            .iter()
            .any(|issue| matches!(issue, Issue::AfterClose | Issue::CommandInBody))
            || matches!(frame, Frame::Reply { .. } | Frame::Disconnect {})
        {
            continue;
        }
        let reply = links[i].reply_event_index;
        let code = reply.and_then(|j| match row.events[j] {
            Frame::Reply { smtp_code, .. } => Some(smtp_code),
            _ => None,
        });
        session.command(i, frame, code, &mut links);
        if let Some(j) = reply {
            links[j].transaction_index = links[i].transaction_index;
            links[j].recipient_position = links[i].recipient_position;
        }
    }
    session.finish(&mut links, Flow::Keep);
    let outcome = if links.iter().any(|l| !l.issues.is_empty()) {
        "gaps"
    } else if summary.transactions.len() == first {
        "empty"
    } else {
        "observed"
    };
    let events = row
        .events
        .into_iter()
        .zip(links)
        .enumerate()
        .map(|(event_index, (frame, links))| Event::Exchange {
            event_index,
            frame,
            links,
        })
        .collect();
    Ok(Observation {
        outcome: outcome.into(),
        pipelining: Some(row.pipelining),
        events,
    })
}

struct Session<'a> {
    policy: &'a Policy,
    connection: usize,
    active: Option<usize>,
    summary: &'a mut ExchangeSummary,
    totals: &'a mut Counts,
}

impl Session<'_> {
    fn finish(&mut self, links: &mut [Links], cause: Flow) {
        let Some(index) = self.active.take() else {
            return;
        };
        let tx = &mut self.summary.transactions[index];
        let action = self
            .policy
            .step(Stage::Finish, None, Some(tx), false, cause);
        action.project(&mut tx.outcome);
        action.count.increment(self.totals);
        if let Some(issue) = action.issue {
            let i = if issue == Issue::MissingBodyEnd {
                tx.data_event_index.unwrap_or(tx.mail_event_index)
            } else {
                tx.mail_event_index
            };
            links[i].flag(issue);
        }
    }

    fn command(&mut self, i: usize, frame: Frame, code: Option<u16>, links: &mut [Links]) {
        let action = self.policy.step(
            frame.stage(),
            code,
            self.active.map(|n| &self.summary.transactions[n]),
            !links[i].issues.is_empty(),
            Flow::Keep,
        );
        if action.flow == Flow::Begin {
            self.finish(links, Flow::Keep);
            self.active = Some(self.summary.transactions.len());
            self.summary.transactions.push(Transaction {
                connection_index: self.connection,
                mail_event_index: i,
                mail_reply_event_index: links[i].reply_event_index,
                mail_code: code,
                ..Transaction::default()
            });
        }
        action.tally.increment(self.summary);
        let link = &mut links[i];
        link.transaction_index = self.active;
        if let Some(issue) = action.issue {
            link.flag(issue);
        }
        if let Some(index) = self.active {
            let tx = &mut self.summary.transactions[index];
            action.project(&mut tx.outcome);
            if let (Frame::Rcpt { recipient_index }, Some(outcome)) = (frame, action.recipient) {
                link.recipient_position = Some(tx.recipients.len());
                tx.recipients.push(Recipient {
                    recipient_index,
                    command_event_index: i,
                    reply_event_index: link.reply_event_index,
                    smtp_code: code,
                    outcome,
                    submitted: false,
                });
            }
            match action.flow {
                Flow::Track => {
                    tx.data_event_index = Some(i);
                    tx.data_reply_event_index = link.reply_event_index;
                    tx.data_code = code;
                    self.policy
                        .record(self.totals, self.policy.raw(Stage::Data, code).next);
                }
                Flow::End => {
                    tx.end_of_data_event_index = Some(i);
                    tx.final_reply_event_index = link.reply_event_index;
                    tx.final_code = code;
                    self.policy.record(self.totals, action.next);
                    self.active = None;
                }
                Flow::Reset => tx.reset_event_index = Some(i),
                _ => {}
            }
        }
        if matches!(action.flow, Flow::Reset | Flow::ResetUnknown) {
            self.finish(links, action.flow);
        } else if action.wire == Wire::Close
            || code.and_then(|c| self.policy.reply(c)) == Some(Wire::Close)
        {
            self.finish(links, Flow::Close);
        }
    }
}
