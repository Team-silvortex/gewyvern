//! Read a reply-only capture or a separate client trace. Neither the number
//! of frames in a segment nor an observed NOOP supplies missing request IDs.
mod exchange;

use super::framed::{self, Connection, Layout, Source};
pub use super::framed::{InputError, MAX_REPORT_BYTES};
use super::tcp::present;
pub use crate::live_capture::memcached::{Operation, Reply};
pub use exchange::{Boundary, Exchange, ExchangeSummary, Pipeline, Request, State};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const KIND: &str = "memcached_evidence";
const BACKEND: &str = "memcached_binary_replies";
const EXCHANGE: &str = "memcached_binary_exchange_trace";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedReply {
    operation: Operation,
    status: u16,
    result: String,
    #[serde(default, deserialize_with = "present")]
    key_bytes: Option<u8>,
    #[serde(default, deserialize_with = "present")]
    value_bytes: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    entries: Option<u32>,
}

impl SavedReply {
    fn check(self) -> Option<Reply> {
        let reply = Reply::checked(
            self.operation,
            self.status,
            self.key_bytes,
            self.value_bytes,
            self.entries,
        )?;
        (self.result == reply.result).then_some(reply)
    }
}

pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub replies: usize,
    pub by_operation: BTreeMap<Operation, usize>,
    pub hits: usize,
    pub empty_hits: usize,
    pub hit_value_bytes: u64,
    pub misses: usize,
    pub stat_entries: usize,
    pub quiet_replies: usize,
    pub quiet_errors: usize,
    pub errors: usize,
    pub errors_by_status: BTreeMap<u16, usize>,
    pub errors_with_later_success: usize,
}

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_payload_segments: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_replies_per_segment: Option<u32>,
    pub replies: Vec<ReplyView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange: Option<Exchange>,
}

#[derive(Debug, Serialize)]
pub struct ReplyView {
    pub event_index: usize,
    #[serde(flatten)]
    pub reply: Reply,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_success_index: Option<usize>,
}

impl ReplyView {
    fn new(event_index: usize, reply: Reply, request_index: Option<usize>) -> Self {
        Self {
            event_index,
            reply,
            request_index,
            next_success_index: None,
        }
    }
}

impl Counts {
    fn record(&mut self, replies: &mut [ReplyView]) {
        let mut next_success = None;
        for view in replies.iter_mut().rev() {
            let r = view.reply;
            self.replies += 1;
            *self.by_operation.entry(r.operation).or_default() += 1;
            self.quiet_replies += usize::from(r.operation.quiet());
            if r.is_error() {
                self.errors += 1;
                self.quiet_errors += usize::from(r.operation.quiet());
                *self.errors_by_status.entry(r.status).or_default() += 1;
                view.next_success_index = next_success;
                self.errors_with_later_success += usize::from(next_success.is_some());
            } else if r.status != 0 {
                self.misses += 1;
            } else {
                next_success = Some(view.event_index);
                self.stat_entries += r.entries.unwrap_or(0) as usize;
                if let Some(n) = r.value_bytes {
                    self.hits += 1;
                    self.empty_hits += usize::from(n == 0);
                    self.hit_value_bytes += u64::from(n);
                }
            }
        }
    }
}

fn consistent_peak(row: &Observation, segments: u32, peak: u32) -> bool {
    // At most one frame can already be mid-body. Each further completion
    // needs at least a header step and a body step in the 512-step loop.
    if peak > 256 || (segments == 0 && peak != 0) {
        return false;
    }
    if row.outcome != "framed" {
        return true; // Faulted sockets withhold events, not segment counters.
    }
    if row.replies.is_empty() {
        return segments == 0;
    }
    let mut frames = row.replies.len() as u32;
    let mut hidden = 0;
    for view in &row.replies {
        frames += view.reply.entries.unwrap_or(0);
        // A STAT error may follow named frames whose count was not exported.
        if view.reply.operation.name() == "stat" && view.reply.status != 0 {
            hidden += 4096;
        }
    }
    peak <= frames + hidden && u64::from(frames) <= u64::from(segments) * u64::from(peak)
}

impl Connection for Observation {
    fn outcome(&self) -> &str {
        &self.outcome
    }

    fn unresolved(&self) -> bool {
        self.exchange.as_ref().is_some_and(Exchange::has_gaps)
    }
}

impl Report {
    fn add(&mut self, mut row: Observation) {
        self.totals.record(&mut row.replies);
        self.push(row);
    }
}

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let source = Source::<SavedReply, exchange::Trace>::decode(
        text,
        BACKEND,
        EXCHANGE,
        Layout::FrameBatches,
    )?;
    let mut report = match source {
        Source::Backend(saved) => {
            let (mut report, rows) = Report::backend(KIND, BACKEND, saved)?;
            for (i, row) in rows.into_iter().enumerate() {
                let peak = row
                    .max_replies_per_segment
                    .ok_or(InputError::InvalidConnection(i))?;
                let mut replies = Vec::with_capacity(row.events.len());
                for (j, saved) in row.events.into_iter().enumerate() {
                    let reply = saved.check().ok_or(InputError::InvalidEvent(i, j))?;
                    replies.push(ReplyView::new(j, reply, None));
                }
                let observation = Observation {
                    outcome: row.outcome,
                    server_payload_segments: Some(row.server_payload_segments),
                    max_replies_per_segment: Some(peak),
                    replies,
                    exchange: None,
                };
                if !consistent_peak(&observation, row.server_payload_segments, peak) {
                    return Err(InputError::InvalidConnection(i));
                }
                report.add(observation);
            }
            report
        }
        Source::Trace(rows) => {
            let mut report = Report::new(KIND, EXCHANGE, rows.len());
            let mut summary = ExchangeSummary::default();
            for (i, row) in rows.into_iter().enumerate() {
                let observation = row
                    .scan(i, &mut summary)
                    .map_err(|j| InputError::InvalidEvent(i, j))?;
                report.add(observation);
            }
            report.exchange_summary = Some(summary);
            report
        }
    };
    report.finish(report.totals.replies);
    Ok(report)
}
