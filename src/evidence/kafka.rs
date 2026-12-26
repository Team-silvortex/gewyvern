//! Offline Produce diagnosis. A broker-data prefix cannot establish the
//! correlation ID, the acknowledgement policy or any partition's result.
mod errors;
mod exchange;
mod input;
mod summary;

use super::framed::{self, Connection};
pub use super::framed::{InputError, MAX_REPORT_BYTES};
pub use errors::BrokerError;
pub use input::{Batch, Frame, Position, Reply};
use serde::Serialize;
use std::collections::BTreeMap;
pub use summary::{
    Attempt, AttemptRef, BatchHistory, ExchangeSummary, Outcome, PartitionOutcome, Request,
    RetryIssue,
};

const TRACE: &str = "kafka_produce_exchange_trace";
pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub produce_requests: usize,
    pub produce_responses: usize,
    pub timeout_markers: usize,
    pub batch_attempts: usize,
    pub record_attempts: u64,
    pub reported_partitions: usize,
    pub by_acks: BTreeMap<i16, usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    NoRequest,
    RepeatedResponse,
    NoAckExpected,
    AmbiguousCorrelation,
    UnmatchedTimeout,
    OutOfOrder,
}

#[derive(Debug, Serialize)]
pub struct Event {
    pub event_index: usize,
    pub request_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<Issue>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unexpected_partition_indexes: Vec<usize>,
    #[serde(flatten)]
    pub frame: Frame,
}

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: &'static str,
    pub events: Vec<Event>,
}

impl Connection for Observation {
    fn outcome(&self) -> &str {
        self.outcome
    }
    fn unresolved(&self) -> bool {
        self.outcome == "gaps"
    }
}

impl Counts {
    fn observe(&mut self, frame: &Frame) {
        match frame {
            Frame::ProduceRequest {
                acks, partitions, ..
            } => {
                self.produce_requests += 1;
                *self.by_acks.entry(*acks).or_default() += 1;
                self.batch_attempts += partitions.len();
                for p in partitions {
                    self.record_attempts += u64::from(p.record_count);
                }
            }
            Frame::ProduceResponse { partitions, .. } => {
                self.produce_responses += 1;
                self.reported_partitions += partitions.len();
            }
            Frame::ClientTimeout { .. } => self.timeout_markers += 1,
        }
    }
}

/// Read only a redacted, independently decoded Produce trace. The connection
/// boundary resets correlation IDs, but explicit retry references may cross it.
pub fn diagnose(text: &str) -> Result<Report, InputError> {
    if text.len() as u64 > MAX_REPORT_BYTES {
        return Err(InputError::TooLarge);
    }
    let rows = framed::trace_rows::<input::Trace>(text, TRACE)?;
    let mut report = Report::new("kafka_evidence", TRACE, rows.len());
    let mut positions = BTreeMap::new();
    let mut summary = ExchangeSummary::default();
    for (connection_index, row) in rows.into_iter().enumerate() {
        let mut socket = exchange::Socket::default();
        let first = summary.requests.len();
        let mut events = Vec::with_capacity(row.events.len());
        for (event_index, frame) in row.events.into_iter().enumerate() {
            let at = Position {
                connection_index,
                event_index,
            };
            let mut event = Event {
                event_index,
                request_index: None,
                issue: None,
                unexpected_partition_indexes: Vec::new(),
                frame,
            };
            if !event.frame.valid() || !socket.observe(at, &mut event, &mut positions, &mut summary)
            {
                return Err(InputError::InvalidEvent(connection_index, event_index));
            }
            report.totals.observe(&event.frame);
            events.push(event);
        }
        let gap = events.iter().any(|e| e.issue.is_some())
            || summary.requests[first..].iter().any(Request::unresolved);
        report.push(Observation {
            outcome: if events.is_empty() {
                "empty"
            } else if gap {
                "gaps"
            } else {
                "observed"
            },
            events,
        });
    }
    summary.finish();
    report.finish(summary.requests.len());
    report.exchange_summary = Some(summary);
    Ok(report)
}
