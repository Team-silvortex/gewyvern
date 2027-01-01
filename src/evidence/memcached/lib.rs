//! Read a reply-only capture or a separate client trace. Neither the number
//! of frames in a segment nor an observed NOOP supplies missing request IDs.
mod exchange;
mod policy;

use gewyvern_evidence::framed::{self, Connection, Layout, Source};
pub use gewyvern_evidence::framed::{InputError, MAX_REPORT_BYTES};
use gewyvern_evidence::observations::present;
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
mod reply;
pub use exchange::{Boundary, Exchange, Pipeline, Request};
pub use policy::{Counts, ExchangeSummary, State};
use policy::{Policy, ResultKind, Stage};
pub use reply::{Operation, Reply};
use serde::{Deserialize, Serialize};

const KIND: &str = "memcached_evidence";
const BACKEND: &str = "memcached_binary_replies";
const EXCHANGE: &str = "memcached_binary_exchange_trace";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedReply<'a> {
    operation: Operation,
    status: u16,
    #[serde(borrow)]
    result: std::borrow::Cow<'a, str>,
    #[serde(default, with = "present")]
    key_bytes: Option<u8>,
    #[serde(default, with = "present")]
    value_bytes: Option<u32>,
    #[serde(default, with = "present")]
    entries: Option<u32>,
}

impl SavedReply<'_> {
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
    fn new(event_index: usize, reply: Reply) -> Self {
        Self {
            event_index,
            reply,
            request_index: None,
            next_success_index: None,
        }
    }
}

impl Counts {
    fn record(&mut self, policy: &Policy, replies: &mut [ReplyView]) {
        let mut next_success = None;
        for view in replies.iter_mut().rev() {
            let r = view.reply;
            self.replies += 1;
            *self.by_operation.entry(r.operation).or_default() += 1;
            self.quiet_replies += usize::from(r.operation.quiet());
            let action = self.apply(policy.step(Stage::Status, None, r.operation, Some(r)));
            match action.result {
                Some(ResultKind::Failure) => {
                    *self.errors_by_status.entry(r.status).or_default() += 1;
                    view.next_success_index = next_success;
                    self.errors_with_later_success += usize::from(next_success.is_some());
                }
                Some(ResultKind::Success) => {
                    next_success = Some(view.event_index);
                    self.stat_entries += r.entries.unwrap_or(0) as usize;
                    self.hit_value_bytes += u64::from(r.value_bytes.unwrap_or(0));
                }
                None => (),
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

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    read(text, policy::compiled())
}

/// Count only uniquely paired replies. A matched quiet boundary settles
/// the wait, not the outcome of each silent command before it.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    diagnose(text)?.compare_ordered(client_completed, |s, _| s.paired_replies)
}

fn read(text: &str, policy: &Policy) -> Result<Report, InputError> {
    match Source::<SavedReply, exchange::Trace>::decode(
        text,
        BACKEND,
        EXCHANGE,
        Layout::FrameBatches,
    )? {
        Source::Backend(capture, rows) => Report::captured(
            KIND,
            capture,
            rows,
            |i, row, totals| {
                let peak = row
                    .max_replies_per_segment
                    .ok_or(InputError::InvalidConnection(i))?;
                let replies = framed::map_events(i, row.events, |j, saved| {
                    Some(ReplyView::new(j, saved.check()?))
                })?;
                let mut observation = Observation {
                    outcome: row.outcome,
                    server_payload_segments: Some(row.server_payload_segments),
                    max_replies_per_segment: Some(peak),
                    replies,
                    exchange: None,
                };
                if !consistent_peak(&observation, row.server_payload_segments, peak) {
                    return Err(InputError::InvalidConnection(i));
                }
                totals.record(policy, &mut observation.replies);
                Ok(observation)
            },
            |t, _| t.replies,
        ),
        Source::Trace(rows) => Report::trace(
            KIND,
            EXCHANGE,
            rows,
            |i, row, totals, summary| {
                let mut observation = exchange::scan(row, i, summary, policy)?;
                totals.record(policy, &mut observation.replies);
                Ok(observation)
            },
            |t, _| t.replies,
        ),
    }
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
