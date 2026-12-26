use super::credit::Ledger;
use super::summary::Socket;
use super::{Credit, Frame, InputError, KIND, Mode, Observation, Report, Side, TRACE};
use crate::export::observations::{bounded, object};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::evidence) struct Trace {
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    pub(in crate::evidence) events: Vec<Ordered>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::evidence) struct Ordered {
    pub(in crate::evidence) from: Side,
    #[serde(deserialize_with = "object")]
    pub(in crate::evidence) frame: Frame,
}

#[derive(Debug, Serialize)]
pub struct Event {
    pub from: Side,
    pub frame: Frame,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<Issue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modeled_credit_after: Option<Credit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    Unmatched,
    StreamIdReuse,
    OutOfOrder,
    AfterReset,
    AfterEnd,
    WrongStage,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pending,
    Complete,
    Reset,
    ResponseEndedThenReset,
    Ambiguous,
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub connection_index: usize,
    pub stream_id: u32,
    pub request_headers_at: usize,
    pub request_end_at: Option<usize>,
    pub informational_at: Vec<usize>,
    pub response_headers_at: Option<usize>,
    pub status: Option<u16>,
    pub response_end_at: Option<usize>,
    pub reset_at: Option<usize>,
    pub state: State,
}

impl Request {
    fn observe(&mut self, from: Side, frame: &Frame, j: usize) -> Result<(), Issue> {
        // Credit can be in flight when either endpoint closes its half.
        if matches!(frame, Frame::WindowUpdate { .. }) {
            return Ok(());
        }
        if self.reset_at.is_some() {
            return Err(Issue::AfterReset);
        }
        if matches!(frame, Frame::RstStream { .. }) {
            self.reset_at = Some(j);
            // A server can send RST_STREAM(NO_ERROR) after a complete response.
            // Preserve the response and never manufacture a client END_STREAM.
            if self.state == State::Pending {
                self.state = if self.response_end_at.is_some() {
                    State::ResponseEndedThenReset
                } else {
                    State::Reset
                };
            }
            return Ok(());
        }
        let end = match from {
            Side::Client => &mut self.request_end_at,
            Side::Server => &mut self.response_end_at,
        };
        if end.is_some() {
            return Err(Issue::AfterEnd);
        }
        match *frame {
            Frame::ResponseHeaders { status, .. } => {
                if self.status.is_some() {
                    return Err(Issue::WrongStage);
                }
                if status < 200 {
                    self.informational_at.push(j);
                } else {
                    self.response_headers_at = Some(j);
                    self.status = Some(status);
                }
            }
            Frame::Data { .. } | Frame::Trailers { .. }
                if from == Side::Server && self.status.is_none() =>
            {
                return Err(Issue::WrongStage);
            }
            _ => {}
        }
        if frame.ends() {
            *end = Some(j);
            if self.request_end_at.is_some() && self.response_end_at.is_some() {
                self.state = State::Complete;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Default, Serialize)]
pub struct ExchangeSummary {
    pub requests: Vec<Request>,
    pub complete: usize,
    pub reset: usize,
    pub response_ended_then_reset: usize,
    pub pending: usize,
    pub ambiguous: usize,
    pub association_issues: usize,
    pub credit_conflicts: usize,
    pub multiplexed_connections: usize,
    pub peak_open_requests: usize,
}

#[derive(Default)]
struct Tracker {
    // Retain settled IDs and orphan markers for the whole socket. A late
    // header block must not claim an earlier anonymous response.
    ids: BTreeMap<u32, Option<usize>>,
    last_opened: u32,
    open: usize,
    peak: usize,
}

impl Tracker {
    fn link(
        &mut self,
        requests: &mut Vec<Request>,
        i: usize,
        j: usize,
        from: Side,
        frame: &Frame,
    ) -> Result<Option<usize>, Issue> {
        let Some(id) = frame.stream_id() else {
            return Ok(None);
        };
        if let Frame::RequestHeaders { end_stream, .. } = *frame {
            if let Some(index) = self.ids.get(&id) {
                if let Some(index) = *index
                    && requests[index].state == State::Pending
                {
                    self.open -= 1;
                    requests[index].state = State::Ambiguous;
                }
                self.ids.insert(id, None);
                return Err(Issue::StreamIdReuse);
            }
            if id <= self.last_opened {
                self.ids.insert(id, None);
                return Err(Issue::OutOfOrder);
            }
            self.last_opened = id;
            let index = requests.len();
            self.ids.insert(id, Some(index));
            self.open += 1;
            self.peak = self.peak.max(self.open);
            requests.push(Request {
                connection_index: i,
                stream_id: id,
                request_headers_at: j,
                request_end_at: end_stream.then_some(j),
                informational_at: Vec::new(),
                response_headers_at: None,
                status: None,
                response_end_at: None,
                reset_at: None,
                state: State::Pending,
            });
            return Ok(Some(index));
        }
        let index = self.ids.entry(id).or_default().ok_or(Issue::Unmatched)?;
        let request = &mut requests[index];
        let was_open = request.state == State::Pending;
        request.observe(from, frame, j)?;
        if was_open && request.state != State::Pending {
            self.open -= 1;
        }
        Ok(Some(index))
    }
}

pub(super) fn read(rows: Vec<Trace>) -> Result<Report, InputError> {
    let mut report = Report::new(KIND, TRACE, rows.len());
    let mut summary = ExchangeSummary::default();
    for (i, trace) in rows.into_iter().enumerate() {
        if trace.events.is_empty() {
            return Err(InputError::InvalidConnection(i));
        }
        let mut socket = Socket::default();
        let mut tracker = Tracker::default();
        let mut ledger = Ledger::default();
        let mut events = Vec::with_capacity(trace.events.len());
        let mut gap = false;
        for (j, Ordered { from, frame }) in trace.events.into_iter().enumerate() {
            if !socket.lane(from).wire.accept(Mode::Trace, from, &frame) {
                return Err(InputError::InvalidEvent(i, j));
            }
            socket.record(from, j, &frame);
            let (request_index, issue) =
                match tracker.link(&mut summary.requests, i, j, from, &frame) {
                    Ok(index) => (index, None),
                    Err(issue) => {
                        gap = true;
                        summary.association_issues += 1;
                        (None, Some(issue))
                    }
                };
            let modeled_credit_after = ledger.apply(from, &frame, request_index.is_some());
            if modeled_credit_after.as_ref().is_some_and(|c| c.conflict) {
                gap = true;
                summary.credit_conflicts += 1;
            }
            events.push(Event {
                from,
                frame,
                request_index,
                issue,
                modeled_credit_after,
            });
        }
        let (streams, interleaved_data) = socket.finish(&mut report.totals, false);
        summary.peak_open_requests = summary.peak_open_requests.max(tracker.peak);
        summary.multiplexed_connections += usize::from(tracker.peak > 1);
        report.push(Observation {
            outcome: "traced".into(),
            server: None,
            client: None,
            push_settings: None,
            events: Some(events),
            peak_open_requests: Some(tracker.peak),
            streams,
            interleaved_data,
            gap: gap || tracker.open != 0,
        });
    }
    for request in &summary.requests {
        match request.state {
            State::Complete => summary.complete += 1,
            State::Pending => summary.pending += 1,
            State::Reset => summary.reset += 1,
            State::ResponseEndedThenReset => summary.response_ended_then_reset += 1,
            State::Ambiguous => summary.ambiguous += 1,
        }
    }
    report.exchange_summary = Some(summary);
    Ok(report)
}
