use super::{Batch, BrokerError, Position};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Acknowledged,
    PartialSuccess,
    AllErrors,
    NoAckRequired,
    Pending,
    TimedOut,
    Incomplete,
    Ambiguous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartitionOutcome {
    Acknowledged,
    Error,
    NoAckRequired,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryIssue {
    NotEarlier,
    NoRequest,
    NoPartition,
    ChangedCount,
    UnresolvedParent,
    NotLatestAttempt,
}

#[derive(Debug, Serialize)]
pub struct Attempt {
    pub topic_index: u32,
    pub partition: u32,
    pub record_count: u32,
    pub batch_index: Option<usize>,
    pub outcome: PartitionOutcome,
    pub response_partition_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<BrokerError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_issue: Option<RetryIssue>,
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub request_at: Position,
    pub correlation_id: i32,
    pub acks: i16,
    pub response_event_index: Option<usize>,
    pub timeout_event_index: Option<usize>,
    pub outcome: Outcome,
    pub partitions: Vec<Attempt>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct AttemptRef {
    pub request_index: usize,
    pub partition_index: usize,
}

#[derive(Debug, Serialize)]
pub struct BatchHistory {
    pub topic_index: u32,
    pub partition: u32,
    pub record_count: u32,
    pub attempts: Vec<AttemptRef>,
    pub first_acknowledged_attempt: Option<AttemptRef>,
    pub acknowledgements: usize,
    pub errors: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct ExchangeSummary {
    pub requests: Vec<Request>,
    pub batches: Vec<BatchHistory>,
    pub acknowledged: usize,
    pub partial_success: usize,
    pub all_errors: usize,
    pub no_ack_required: usize,
    pub pending: usize,
    pub timed_out: usize,
    pub incomplete: usize,
    pub ambiguous: usize,
    pub acknowledged_partitions: usize,
    pub leader_acknowledgements: usize,
    pub all_isr_acknowledgements: usize,
    pub partition_errors: usize,
    pub unconfirmed_partitions: usize,
    pub unknown_partitions: usize,
    pub errors_by_code: BTreeMap<i16, usize>,
    pub client_timeouts: usize,
    pub late_responses: usize,
    pub unlinked_events: usize,
    pub unexpected_partitions: usize,
    pub out_of_order_responses: usize,
    pub retries: usize,
    pub unlinked_retries: usize,
    pub acknowledged_batches: usize,
    pub acknowledged_records: u64,
    pub acknowledged_on_retry: usize,
    pub multiple_acknowledgements: usize,
}

impl ExchangeSummary {
    // The source explicitly points to the preceding send of this batch.
    // Similar counts, offsets, error codes or correlation IDs are not links.
    fn predecessor(
        &self,
        positions: &BTreeMap<Position, usize>,
        now: Position,
        at: Position,
        batch: &Batch,
    ) -> Result<usize, RetryIssue> {
        if at >= now {
            return Err(RetryIssue::NotEarlier);
        }
        let index = *positions.get(&at).ok_or(RetryIssue::NoRequest)?;
        let previous = self.requests[index]
            .partitions
            .iter()
            .find(|p| p.topic_index == batch.topic_index && p.partition == batch.partition)
            .ok_or(RetryIssue::NoPartition)?;
        if previous.record_count != batch.record_count {
            return Err(RetryIssue::ChangedCount);
        }
        let b = previous.batch_index.ok_or(RetryIssue::UnresolvedParent)?;
        if self.batches[b].attempts.last().map(|a| a.request_index) != Some(index) {
            return Err(RetryIssue::NotLatestAttempt);
        }
        Ok(b)
    }

    pub(super) fn start(
        &mut self,
        positions: &mut BTreeMap<Position, usize>,
        request_at: Position,
        correlation_id: i32,
        acks: i16,
        batches: &[Batch],
    ) -> usize {
        let request_index = self.requests.len();
        let mut partitions = Vec::with_capacity(batches.len());
        for (partition_index, batch) in batches.iter().enumerate() {
            let link = if let Some(at) = batch.retry_of {
                self.predecessor(positions, request_at, at, batch)
            } else {
                self.batches.push(BatchHistory {
                    topic_index: batch.topic_index,
                    partition: batch.partition,
                    record_count: batch.record_count,
                    attempts: Vec::new(),
                    first_acknowledged_attempt: None,
                    acknowledgements: 0,
                    errors: 0,
                });
                Ok(self.batches.len() - 1)
            };
            if let Ok(i) = link {
                self.batches[i].attempts.push(AttemptRef {
                    request_index,
                    partition_index,
                });
                self.retries += usize::from(batch.retry_of.is_some());
            } else {
                self.unlinked_retries += 1;
            }
            partitions.push(Attempt {
                topic_index: batch.topic_index,
                partition: batch.partition,
                record_count: batch.record_count,
                batch_index: link.ok(),
                outcome: if acks == 0 {
                    PartitionOutcome::NoAckRequired
                } else {
                    PartitionOutcome::Unknown
                },
                response_partition_index: None,
                error: None,
                retry_issue: link.err(),
            });
        }
        self.requests.push(Request {
            request_at,
            correlation_id,
            acks,
            response_event_index: None,
            timeout_event_index: None,
            outcome: if acks == 0 {
                Outcome::NoAckRequired
            } else {
                Outcome::Pending
            },
            partitions,
        });
        positions.insert(request_at, request_index);
        request_index
    }

    pub(super) fn finish(&mut self) {
        for r in &self.requests {
            match r.outcome {
                Outcome::Acknowledged => self.acknowledged += 1,
                Outcome::PartialSuccess => self.partial_success += 1,
                Outcome::AllErrors => self.all_errors += 1,
                Outcome::Pending => self.pending += 1,
                Outcome::NoAckRequired => self.no_ack_required += 1,
                Outcome::TimedOut => self.timed_out += 1,
                Outcome::Incomplete => self.incomplete += 1,
                Outcome::Ambiguous => self.ambiguous += 1,
            }
            for a in &r.partitions {
                match a.outcome {
                    PartitionOutcome::NoAckRequired => self.unconfirmed_partitions += 1,
                    PartitionOutcome::Unknown => self.unknown_partitions += 1,
                    PartitionOutcome::Acknowledged => {
                        self.acknowledged_partitions += 1;
                        self.leader_acknowledgements += usize::from(r.acks == 1);
                        self.all_isr_acknowledgements += usize::from(r.acks == -1);
                    }
                    PartitionOutcome::Error => self.partition_errors += 1,
                }
                if let Some(error) = &a.error {
                    *self.errors_by_code.entry(error.code).or_default() += 1;
                }
            }
        }
        for b in &mut self.batches {
            for (n, link) in b.attempts.iter().enumerate() {
                let attempt = &self.requests[link.request_index].partitions[link.partition_index];
                match attempt.outcome {
                    PartitionOutcome::Acknowledged => {
                        b.acknowledgements += 1;
                        if b.acknowledgements == 1 {
                            b.first_acknowledged_attempt = Some(*link);
                            self.acknowledged_batches += 1;
                            self.acknowledged_records += u64::from(b.record_count);
                            self.acknowledged_on_retry += usize::from(n > 0);
                        }
                    }
                    PartitionOutcome::Error => b.errors += 1,
                    _ => {}
                }
            }
            self.multiple_acknowledgements += usize::from(b.acknowledgements > 1);
        }
    }
}
