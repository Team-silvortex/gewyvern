use super::policy::{BoundIndexes, Fence, Policy, Scope, Stage};
use super::{ExchangeSummary, InputError, Observation, Operation, Reply, ReplyView, State};
use gewyvern_evidence::framed::ordered::Prefix;
use gewyvern_evidence::machine::settle;
use gewyvern_evidence::observations::present;
use serde::{Deserialize, Serialize};

pub(super) type Trace = gewyvern_evidence::framed::Events<Event>;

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

impl Request {
    fn unresolved(&self) -> bool {
        self.reply_index.is_none() && self.boundary.is_none()
    }
}

impl Exchange {
    pub(super) fn has_gaps(&self) -> bool {
        !self.unmatched_reply_indexes.is_empty()
            || !self.ambiguous_reply_indexes.is_empty()
            || self.requests.iter().any(Request::unresolved)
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
        settle!(policy, summary, self.requests[0..], |i, r| (r.state, None) => action {
            summary.quiet_requests += usize::from(r.operation.quiet());
        });
    }
}

impl Event {
    fn input(&self) -> Option<(Stage, Option<Reply>)> {
        let fields = (self.status, self.key_bytes, self.value_bytes, self.entries);
        match (self.direction, fields) {
            (Direction::Request, (None, None, None, None)) => Some((Stage::Request, None)),
            (Direction::Reply, (Some(status), key, value, entries)) => {
                let reply = Reply::checked(self.operation, status, key, value, entries)?;
                Some((Stage::Reply, Some(reply)))
            }
            _ => None,
        }
    }
}

#[derive(Default)]
struct Tracker {
    exchange: Exchange,
    indexes: BoundIndexes,
    prefix: Prefix,
}

impl Tracker {
    fn bound_silence(
        &mut self,
        end: usize,
        reply_index: usize,
        fence: Fence,
        scope: Scope,
        events: &[Event],
        policy: &Policy,
    ) {
        let rows = &mut self.exchange.requests;
        // Only a full prefix advances the floor. An adjacent run borrows it.
        let mut copy = self.prefix;
        let cursor = match fence {
            Fence::None => return,
            Fence::Run => &mut copy,
            Fence::Prefix => &mut self.prefix,
        };
        let Some(before) = cursor.through(rows, end) else {
            return;
        };
        let boundary = Boundary {
            operation: rows[end].operation,
            request_index: rows[end].request_index,
            reply_index,
        };
        let mut following = boundary.request_index;
        for j in before.rev() {
            let r = &mut rows[j];
            let action = policy.step(Stage::Finish, Some(r.state), r.operation, None);
            if fence == Fence::Run
                && (r.request_index + 1 != following || action.fence != Fence::Run)
            {
                break;
            }
            following = r.request_index;
            if let Some(next) = action.next
                && r.unresolved()
                && self
                    .indexes
                    .slot_open(scope, events[r.request_index].tag, r.operation.code())
                    .resolve(j, action)
            {
                r.state = next;
                r.boundary = Some(boundary);
            }
        }
    }
}

pub(super) fn scan(
    trace: Trace,
    index: usize,
    summary: &mut ExchangeSummary,
    policy: &Policy,
) -> Result<Observation, InputError> {
    let scope = policy.identity().scope.ok_or(InputError::InvalidReport)?;
    let mut tracker = Tracker::default();
    let requests = trace
        .events
        .iter()
        .filter(|e| matches!(e.direction, Direction::Request))
        .count();
    tracker.exchange.requests.reserve_exact(requests);
    let mut replies = Vec::with_capacity(trace.events.len() - requests);
    for (i, e) in trace.events.iter().enumerate() {
        let invalid = || InputError::InvalidEvent(index, i);
        let (stage, reply) = e.input().ok_or_else(invalid)?;
        let slot = tracker.indexes.slot_open(scope, e.tag, e.operation.code());
        let rows = &mut tracker.exchange.requests;
        // A broader collision scope never permits a wrong-opcode reply.
        let current = slot
            .index()
            .filter(|&j| reply.is_none() || rows[j].operation == e.operation);
        let prior = current.map(|j| rows[j].state);
        let action = policy.step(stage, prior, e.operation, reply);
        let Some(reply) = reply else {
            let state = action.next.ok_or_else(invalid)?;
            slot.begin(
                action,
                rows,
                || Request {
                    request_index: i,
                    operation: e.operation,
                    state,
                    reply_index: None,
                    boundary: None,
                },
                |previous| {
                    if previous.unresolved() {
                        previous.state = state;
                    }
                },
            )
            .ok_or_else(invalid)?;
            continue;
        };
        let mut view = ReplyView::new(i, reply);
        summary.apply(action);
        match current {
            None => tracker.exchange.unmatched_reply_indexes.push(i),
            Some(j) if rows[j].unresolved() && action.next.is_some() => {
                if !slot.resolve(j, action) {
                    return Err(InputError::InvalidReport);
                }
                let r = &mut rows[j];
                action.project(&mut r.state);
                r.reply_index = Some(i);
                view.request_index = Some(r.request_index);
                tracker.bound_silence(j, i, action.fence, scope, &trace.events, policy);
            }
            Some(_) => tracker.exchange.ambiguous_reply_indexes.push(i),
        }
        replies.push(view);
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
