use super::{Observation, Operation, Reply, ReplyView, present};
use crate::export::observations::bounded;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, btree_map::Entry};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    events: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "lowercase")]
enum Direction {
    Request,
    Reply,
}

// Both directions share a fixed header. Decode fields directly, even if
// "type" is last, rather than buffering an entire map for a tagged enum.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    #[serde(rename = "type")]
    direction: Direction,
    operation: Operation,
    tag: u32,
    #[serde(default, deserialize_with = "present")]
    status: Option<u16>,
    #[serde(default, deserialize_with = "present")]
    key_bytes: Option<u8>,
    #[serde(default, deserialize_with = "present")]
    value_bytes: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    entries: Option<u32>,
}

#[derive(Debug, Default, Serialize)]
pub struct ExchangeSummary {
    pub requests: usize,
    pub quiet_requests: usize,
    pub paired_replies: usize,
    pub quiet_without_reply: usize,
    pub pending_requests: usize,
    pub ambiguous_requests: usize,
    pub unmatched_replies: usize,
    pub ambiguous_replies: usize,
    pub max_consecutive_requests: usize,
    pub pipelined_connection_indexes: Vec<usize>,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Replied,
    QuietWithoutReply,
    Pending,
    Ambiguous,
}

impl Exchange {
    pub(super) fn has_gaps(&self) -> bool {
        !self.unmatched_reply_indexes.is_empty()
            || !self.ambiguous_reply_indexes.is_empty()
            || self
                .requests
                .iter()
                .any(|r| matches!(r.state, State::Pending | State::Ambiguous))
    }

    fn summarize(&self, index: usize, summary: &mut ExchangeSummary) {
        if !self.pipelines.is_empty() {
            summary.pipelined_connection_indexes.push(index);
        }
        summary.requests += self.requests.len();
        summary.unmatched_replies += self.unmatched_reply_indexes.len();
        summary.ambiguous_replies += self.ambiguous_reply_indexes.len();
        for r in &self.requests {
            summary.quiet_requests += usize::from(r.operation.quiet());
            match r.state {
                State::Replied => summary.paired_replies += 1,
                State::Pending => summary.pending_requests += 1,
                State::Ambiguous => summary.ambiguous_requests += 1,
                State::QuietWithoutReply => summary.quiet_without_reply += 1,
            }
        }
    }
}

enum Slot {
    Waiting(usize),
    Ambiguous,
}

#[derive(Default)]
struct Tracker {
    exchange: Exchange,
    open: BTreeMap<(u32, Operation), Slot>,
    // Indexed by request ordinal, never by the client's tag. No tags escape.
    tags: Vec<u32>,
    noop_floor: usize,
    run: usize,
}

impl Tracker {
    fn request(&mut self, i: usize, operation: Operation, tag: u32) {
        let e = &mut self.exchange;
        self.run += 1;
        if self.run == 2 {
            e.pipelines.push(Pipeline {
                first_request_index: i - 1,
                requests: 2,
            });
        } else if self.run > 2
            && let Some(pipeline) = e.pipelines.last_mut()
        {
            pipeline.requests = self.run;
        }

        let state = match self.open.entry((tag, operation)) {
            Entry::Vacant(v) => {
                v.insert(Slot::Waiting(e.requests.len()));
                State::Pending
            }
            Entry::Occupied(mut o) => {
                // Quiet commands can omit responses. Counting down later
                // replies cannot resolve an overlapping reuse of this key.
                if let Slot::Waiting(j) = o.insert(Slot::Ambiguous) {
                    e.requests[j].state = State::Ambiguous;
                }
                State::Ambiguous
            }
        };
        self.tags.push(tag);
        e.requests.push(Request {
            request_index: i,
            operation,
            state,
            reply_index: None,
            boundary: None,
        });
    }

    fn reply(&mut self, i: usize, reply: Reply, tag: u32) -> ReplyView {
        self.run = 0;
        let key = (tag, reply.operation);
        let request_index = match self.open.get(&key) {
            Some(&Slot::Waiting(j)) => {
                self.open.remove(&key);
                let request = &mut self.exchange.requests[j];
                request.state = State::Replied;
                request.reply_index = Some(i);
                let index = request.request_index;
                self.bound_silence(j, reply, i);
                Some(index)
            }
            Some(Slot::Ambiguous) => {
                self.exchange.ambiguous_reply_indexes.push(i);
                None
            }
            None => {
                self.exchange.unmatched_reply_indexes.push(i);
                None
            }
        };
        ReplyView::new(i, reply, request_index)
    }

    fn bound_silence(&mut self, end: usize, reply: Reply, reply_index: usize) {
        let requests = &mut self.exchange.requests;
        let start = match (reply.operation.name(), reply.status) {
            ("noop", 0) => {
                // Bound by the NOOP request, not the time its reply arrived.
                let start = self.noop_floor;
                self.noop_floor = start.max(end + 1);
                start
            }
            ("get" | "getk", 0 | 1) => {
                // Only an immediately preceding multi-get run. A normal
                // read is never a delimiter for a write, GATQ or QUITQ.
                let mut start = end;
                while start > self.noop_floor
                    && requests[start - 1].request_index + 1 == requests[start].request_index
                    && matches!(requests[start - 1].operation.name(), "getq" | "getkq")
                {
                    start -= 1;
                }
                start
            }
            _ => return,
        };
        let boundary = Boundary {
            operation: reply.operation,
            request_index: requests[end].request_index,
            reply_index,
        };
        for (r, &tag) in requests.iter_mut().zip(&self.tags).take(end).skip(start) {
            if r.state == State::Pending && r.operation.quiet() && r.operation.name() != "quitq" {
                self.open.remove(&(tag, r.operation));
                r.state = State::QuietWithoutReply;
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
    ) -> Result<Observation, usize> {
        let mut tracker = Tracker::default();
        let mut replies = Vec::new();
        for (i, e) in self.events.into_iter().enumerate() {
            match (e.direction, e.status, e.key_bytes, e.value_bytes, e.entries) {
                (Direction::Request, None, None, None, None) => {
                    tracker.request(i, e.operation, e.tag);
                    summary.max_consecutive_requests =
                        summary.max_consecutive_requests.max(tracker.run);
                }
                (Direction::Reply, Some(status), key, value, entries) => {
                    let reply =
                        Reply::checked(e.operation, status, key, value, entries).ok_or(i)?;
                    replies.push(tracker.reply(i, reply, e.tag));
                }
                _ => return Err(i),
            }
        }
        tracker.exchange.summarize(index, summary);
        Ok(Observation {
            outcome: "trace".into(),
            server_payload_segments: None,
            max_replies_per_segment: None,
            replies,
            exchange: Some(tracker.exchange),
        })
    }
}
