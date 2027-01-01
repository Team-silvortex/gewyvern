//! Offline Produce diagnosis. A broker-data prefix cannot establish the
//! correlation ID, the acknowledgement policy or any partition's result.
mod errors;
mod exchange;
mod input;
mod policy;
mod summary;

pub use errors::BrokerError;
use gewyvern_evidence::framed;
pub use gewyvern_evidence::framed::{InputError, MAX_REPORT_BYTES};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
pub use input::{Batch, Frame, Position, Reply};
pub use policy::{ExchangeSummary, Outcome, PartitionOutcome};
use serde::Serialize;
use std::collections::BTreeMap;
pub use summary::{Attempt, AttemptRef, BatchHistory, Request, RetryIssue};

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

pub type Observation = framed::EventLog<Event>;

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
    diagnose_with(text, policy::compiled())
}

/// Each Produce attempt needs one response with the exact partition set.
/// Broker errors are results; an incomplete list is not a complete response.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    diagnose(text)?.compare_ordered(client_completed, |s, _| {
        s.acknowledged + s.partial_success + s.all_errors
    })
}

gewyvern_evidence::count_report!(Report => BatchAckReport {
    batch_ack_check: BatchAckCheck { client_acknowledged_batches, observed_acknowledged_batches }
});

/// Only the first positive result for a linked batch counts, even if the
/// original and the retry both received positive replies.
pub fn compare_acknowledged_batches(
    report: Report,
    client_acknowledged_batches: u64,
) -> Result<BatchAckReport, InputError> {
    let observed = report.ordered_summary()?.acknowledged_batches;
    Ok(BatchAckReport::compare(
        report,
        client_acknowledged_batches,
        observed,
    ))
}

fn diagnose_with(text: &str, policy: &policy::Policy) -> Result<Report, InputError> {
    let rows = framed::trace_rows::<input::Trace>(text, TRACE)?;
    let mut positions = BTreeMap::new();
    Report::trace(
        "kafka_evidence",
        TRACE,
        rows,
        |connection_index, row, totals, summary| {
            let mut socket = exchange::Socket::default();
            let first = summary.requests.len();
            let events = framed::map_events(connection_index, row.events, |event_index, frame| {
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
                if !event.frame.valid()
                    || !socket.observe(at, &mut event, &mut positions, summary, policy)
                {
                    return None;
                }
                totals.observe(&event.frame);
                Some(event)
            })?;
            let unresolved = summary.settle(first, policy);
            let gap = unresolved || events.iter().any(|e| e.issue.is_some());
            Ok(Observation {
                outcome: if events.is_empty() {
                    "empty"
                } else if gap {
                    "gaps"
                } else {
                    "observed"
                },
                events,
            })
        },
        |_, summary| {
            summary.finish();
            summary.requests.len()
        },
    )
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
