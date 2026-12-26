//! Read Core NATS delivery evidence offline. A captured size cannot
//! identify a subject, subscription, queue, request or server status.
mod exchange;
mod input;
mod request;
mod subject;
mod subscription;
mod summary;

use super::framed::{self, Connection, Layout, Source};
pub use super::framed::{InputError, MAX_REPORT_BYTES};
pub use input::{Frame, Marker, Saved};
use serde::Serialize;
pub use subject::Subject;
pub use summary::{
    ExchangeSummary, Issue, Links, Outcome, Position, Publish, PublishKind, Request, Subscription,
    SubscriptionState,
};

const KIND: &str = "nats_evidence";
const BACKEND: &str = "nats_core_messages";
const TRACE: &str = "nats_core_exchange_trace";
pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub messages: usize,
    pub header_messages: usize,
    pub empty_payloads: usize,
    pub payload_bytes: u64,
    pub header_bytes: u64,
}

impl Counts {
    fn record(&mut self, payload: u32, header: Option<u16>) {
        self.messages += 1;
        self.header_messages += usize::from(header.is_some());
        self.empty_payloads += usize::from(payload == 0);
        self.payload_bytes += u64::from(payload);
        self.header_bytes += u64::from(header.unwrap_or(0));
    }
}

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
    match Source::<Saved, input::Trace>::decode(text, BACKEND, TRACE, Layout::SilentGreeting)? {
        Source::Backend(capture, rows) => Report::captured(
            KIND,
            capture,
            rows,
            |i, row, totals| {
                let events = framed::map_events(i, row.events, |event_index, message| {
                    let (payload, header) = message.sizes()?;
                    totals.record(payload, header);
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
            |totals| exchange::scan(rows, totals),
            |_, summary| summary.subscriptions.len() + summary.publishes.len(),
        ),
    }
}
