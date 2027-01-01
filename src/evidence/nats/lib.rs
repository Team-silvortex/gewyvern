//! Read Core NATS delivery evidence offline. A captured size cannot
//! identify a subject, subscription, queue, request or server status.
mod exchange;
mod input;
mod policy;
mod request;
mod subject;
mod subscription;
mod summary;

use gewyvern_evidence::framed::{self, Connection, Layout, Source};
pub use gewyvern_evidence::framed::{InputError, MAX_REPORT_BYTES};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
pub use input::{Frame, Marker, Saved};
pub use policy::{Counts, ExchangeSummary, Issue, Outcome, SubscriptionState};
use serde::Serialize;
pub use subject::Subject;
pub use summary::{Links, Position, Publish, PublishKind, Request, Subscription};

const KIND: &str = "nats_evidence";
const BACKEND: &str = "nats_core_messages";
const TRACE: &str = "nats_core_exchange_trace";
pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Event {
    Captured {
        event_index: usize,
        #[serde(flatten)]
        message: Saved,
    },
    Exchange {
        event_index: usize,
        #[serde(flatten)]
        marker: Marker,
        #[serde(flatten)]
        links: Links,
    },
}

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_payload_segments: Option<u32>,
    pub events: Vec<Event>,
}

impl Connection for Observation {
    fn outcome(&self) -> &str {
        &self.outcome
    }
}

/// A saved capture exposes MSG/HMSG sizes only. Correlation is reserved
/// for independently normalized traces with explicit causal evidence.
pub fn diagnose(text: &str) -> Result<Report, InputError> {
    read(text, policy::compiled())
}

/// A requester can receive several answers, or an explicit no-responders
/// notification. Both end one request. A local timeout is not a receipt.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    diagnose(text)?.compare_ordered(client_completed, |s, _| s.answered + s.no_responders)
}

gewyvern_evidence::count_report!(Report => ReplyReceiptReport {
    reply_receipt_check: ReplyReceiptCheck { client_received_replies, observed_received_replies }
});

/// Distinct on-time response publications received on the requester's
/// connection. Duplicate subscription copies, 503 and late replies are separate.
pub fn compare_received_replies(
    report: Report,
    client_received_replies: u64,
) -> Result<ReplyReceiptReport, InputError> {
    let observed = report.ordered_summary()?.replies_received;
    Ok(ReplyReceiptReport::compare(
        report,
        client_received_replies,
        observed,
    ))
}

fn read(text: &str, policy: &policy::Policy) -> Result<Report, InputError> {
    match Source::<Saved, input::Trace>::decode(text, BACKEND, TRACE, Layout::SilentGreeting)? {
        Source::Backend(capture, rows) => Report::captured(
            KIND,
            capture,
            rows,
            |i, row, totals| {
                let events = framed::map_events(i, row.events, |event_index, message| {
                    let (payload, header) = message.sizes()?;
                    policy.message(totals, payload, header);
                    Some(Event::Captured {
                        event_index,
                        message,
                    })
                })?;
                Ok(Observation {
                    outcome: row.outcome,
                    server_payload_segments: Some(row.server_payload_segments),
                    events,
                })
            },
            |t, _| t.messages,
        ),
        Source::Trace(rows) => Report::correlated(
            KIND,
            TRACE,
            |totals| exchange::scan(rows, totals, policy),
            |_, summary| summary.subscriptions.len() + summary.publishes.len(),
        ),
    }
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
