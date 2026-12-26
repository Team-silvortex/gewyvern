use super::super::framed::ordered::Prefix;
use super::policy::{Fence, Policy, Stage};
use super::{ExchangeSummary, State};
use super::{Observation, Operation, Reply, ReplyView};
use crate::export::observations::present;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, btree_map::Entry};

pub(super) type Trace = super::super::framed::Events<Event>;

#[derive(Clone, Copy, Deserialize)]
#[serde(field_identifier, rename_all = "lowercase")]
enum Direction {
    Request,
    Reply,
}

// Both directions share a fixed header. Decode fields directly, even if
// "type" is last, rather than buffering an entire map for a tagged enum.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Event {
    #[serde(rename = "type")]
    direction: Direction,
    operation: Operation,
    tag: u32,
    #[serde(default, with = "present")]
    status: Option<u16>,
    #[serde(default, with = "present")]
    key_bytes: Option<u8>,
    #[serde(default, with = "present")]
    value_bytes: Option<u32>,
    #[serde(default, with = "present")]
    entries: Option<u32>,
}

#[derive(Debug, Default, Serialize)]
pub struct Exchange {
    pub requests: Vec<Request>,
    pub pipelines: Vec<Pipeline>,
    pub unmatched_reply_indexes: Vec<usize>,
    pub ambiguous_reply_indexes: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct Pipeline {
    pub first_request_index: usize,
    pub requests: usize,
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub request_index: usize,
    pub operation: Operation,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boundary: Option<Boundary>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Boundary {
    pub operation: Operation,
    pub request_index: usize,
    pub reply_index: usize,
}

impl Exchange {
    pub(super) fn has_gaps(&self) -> bool {
        !self.unmatched_reply_indexes.is_empty()
            || !self.ambiguous_reply_indexes.is_empty()
            || self
                .requests
                .iter()
                .any(|r| r.reply_index.is_none() && r.boundary.is_none())
    }

    fn summarize(&mut self, index: usize, summary: &mut ExchangeSummary, policy: &Policy) {
        let adjacent = |a: &Request, b: &Request| a.request_index + 1 == b.request_index;
        for run in self.requests.chunk_by(adjacent) {
            summary.max_consecutive_requests = summary.max_consecutive_requests.max(run.len());
            if run.len() > 1 {
                self.pipelines.push(Pipeline {
                    first_request_index: run[0].request_index,
                    requests: run.len(),
                });
            }
        }
        if !self.pipelines.is_empty() {
            summary.pipelined_connection_indexes.push(index);
        }
        summary.requests += self.requests.len();
        for r in &self.requests {
            summary.quiet_requests += usize::from(r.operation.quiet());
            policy.summary(r.state, None).tally.increment(summary);
        }
    }
}

impl Event {
    fn key(&self) -> (u32, Operation) {
        (self.tag, self.operation)
    }
}

#[derive(Default)]
struct Tracker {
    exchange: Exchange,
    open: BTreeMap<(u32, Operation), usize>,
    prefix: Prefix,
}

impl Tracker {
    fn request(&mut self, i: usize, event: &Event, policy: &Policy) -> Option<()> {
        let rows = &mut self.exchange.requests;
        let previous = self.open.insert(event.key(), rows.len());
        let prior = previous.map(|j| rows[j].state);
        let state = policy
            .step(Stage::Request, prior, event.operation, None)
            .next?;
        if let Some(j) = previous {
            rows[j].state = state;
        }
        rows.push(Request {
            request_index: i,
            operation: event.operation,
            state,
            reply_index: None,
            boundary: None,
        });
        Some(())
    }

    fn reply(
        &mut self,
        i: usize,
        reply: Reply,
        events: &[Event],
        policy: &Policy,
        summary: &mut ExchangeSummary,
    ) -> ReplyView {
        let slot = match self.open.entry(events[i].key()) {
            Entry::Occupied(slot) => Some(slot),
            Entry::Vacant(_) => None,
        };
        let state = slot
            .as_ref()
            .map(|s| self.exchange.requests[*s.get()].state);
        let action = policy.step(Stage::Reply, state, reply.operation, Some(reply));
        action.tally.increment(summary);
        let mut view = ReplyView::new(i, reply);
        match slot {
            Some(slot) if action.next.is_some() => {
                let j = slot.remove();
                let r = &mut self.exchange.requests[j];
                action.project(&mut r.state);
                r.reply_index = Some(i);
                view.request_index = Some(r.request_index);
                self.bound_silence(j, i, action.fence, events, policy);
            }
            Some(_) => self.exchange.ambiguous_reply_indexes.push(i),
            None => self.exchange.unmatched_reply_indexes.push(i),
        }
        view
    }

    fn bound_silence(
        &mut self,
        end: usize,
        reply_index: usize,
        fence: Fence,
        events: &[Event],
        policy: &Policy,
    ) {
        let rows = &mut self.exchange.requests;
        // Only a full prefix advances the floor. An adjacent run borrows it.
        let mut cursor = self.prefix;
        let Some(before) = cursor.through(rows, end) else {
            return;
        };
        match fence {
            Fence::None => return,
            Fence::Prefix => self.prefix = cursor,
            Fence::Run => (),
        }
        let boundary = Boundary {
            operation: rows[end].operation,
            request_index: rows[end].request_index,
            reply_index,
        };
        let mut following = boundary.request_index;
        for r in rows[before].iter_mut().rev() {
            let action = policy.step(Stage::Finish, Some(r.state), r.operation, None);
            if fence == Fence::Run
                && (r.request_index + 1 != following || action.fence != Fence::Run)
            {
                break;
            }
            following = r.request_index;
            if let Some(next) = action.next {
                self.open.remove(&events[r.request_index].key());
                r.state = next;
                r.boundary = Some(boundary);
            }
        }
    }
}

impl Trace {
    pub(super) fn scan(
        self,
        index: usize,
        summary: &mut ExchangeSummary,
        policy: &Policy,
    ) -> Result<Observation, usize> {
        let mut tracker = Tracker::default();
        let mut replies = Vec::new();
        for (i, e) in self.events.iter().enumerate() {
            match (e.direction, e.status, e.key_bytes, e.value_bytes, e.entries) {
                (Direction::Request, None, None, None, None) => {
                    tracker.request(i, e, policy).ok_or(i)?
                }
                (Direction::Reply, Some(status), key, value, entries) => {
                    let reply =
                        Reply::checked(e.operation, status, key, value, entries).ok_or(i)?;
                    replies.push(tracker.reply(i, reply, &self.events, policy, summary));
                }
                _ => return Err(i),
            }
        }
        tracker.exchange.summarize(index, summary, policy);
        Ok(Observation {
            outcome: "trace".into(),
            server_payload_segments: None,
            max_replies_per_segment: None,
            replies,
            exchange: Some(tracker.exchange),
        })
    }
}
