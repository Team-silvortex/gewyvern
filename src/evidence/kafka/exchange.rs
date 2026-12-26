use super::{
    BrokerError, Event, ExchangeSummary, Frame, Issue, Outcome, PartitionOutcome, Position, Reply,
    Request,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum Slot {
    Pending(usize),
    Closed,
    NoAck,
    Ambiguous,
}

#[derive(Default)]
pub(super) struct Socket {
    slots: BTreeMap<i32, Slot>,
    waiting: BTreeSet<usize>,
}

impl Socket {
    pub(super) fn observe(
        &mut self,
        at: Position,
        event: &mut Event,
        positions: &mut BTreeMap<Position, usize>,
        summary: &mut ExchangeSummary,
    ) -> bool {
        match &event.frame {
            Frame::ProduceRequest {
                correlation_id,
                acks,
                partitions,
            } => {
                let i = summary.start(positions, at, *correlation_id, *acks, partitions);
                event.request_index = Some(i);
                let slot = self.slots.entry(*correlation_id).or_insert(Slot::Closed);
                if *acks == 0 {
                    // No reply slot: in particular, never consume the next
                    // acknowledged request's response for this send.
                    if matches!(*slot, Slot::Closed) {
                        *slot = Slot::NoAck;
                    }
                    return true;
                }
                match *slot {
                    Slot::Pending(_) | Slot::Ambiguous => {
                        if let Slot::Pending(old) = *slot {
                            self.waiting.remove(&old);
                            summary.requests[old].outcome = Outcome::Ambiguous;
                        }
                        // A timeout is not a broker reply. Reusing its ID
                        // while a late reply is possible poisons only this ID.
                        *slot = Slot::Ambiguous;
                        event.issue = Some(Issue::AmbiguousCorrelation);
                        summary.requests[i].outcome = Outcome::Ambiguous;
                    }
                    _ => {
                        *slot = Slot::Pending(i);
                        self.waiting.insert(i);
                    }
                }
            }
            Frame::ClientTimeout {
                correlation_id,
                request_event_index,
            } => {
                if let Some(&Slot::Pending(i)) = self.slots.get(correlation_id)
                    && summary.requests[i].request_at.event_index == *request_event_index
                    && summary.requests[i].timeout_event_index.is_none()
                {
                    summary.client_timeouts += 1;
                    summary.requests[i].timeout_event_index = Some(at.event_index);
                    summary.requests[i].outcome = Outcome::TimedOut;
                    event.request_index = Some(i);
                } else {
                    event.issue = Some(Issue::UnmatchedTimeout);
                    summary.unlinked_events += 1;
                }
            }
            Frame::ProduceResponse {
                correlation_id,
                partitions,
            } => {
                let i = match self.slots.get(correlation_id).copied() {
                    Some(Slot::Pending(i)) => i,
                    other => {
                        event.issue = Some(match other {
                            Some(Slot::Closed) => Issue::RepeatedResponse,
                            Some(Slot::NoAck) => Issue::NoAckExpected,
                            Some(Slot::Ambiguous) => Issue::AmbiguousCorrelation,
                            _ => Issue::NoRequest,
                        });
                        summary.unlinked_events += 1;
                        return true;
                    }
                };
                // Kafka responses are ordered per socket. Keep the unique
                // ID match, but surface a hole or inversion in the transcript.
                if self.waiting.first() != Some(&i) {
                    summary.out_of_order_responses += 1;
                    event.issue = Some(Issue::OutOfOrder);
                }
                self.waiting.remove(&i);
                self.slots.insert(*correlation_id, Slot::Closed);
                event.request_index = Some(i);
                let req = &mut summary.requests[i];
                req.response_event_index = Some(at.event_index);
                summary.late_responses += usize::from(req.timeout_event_index.is_some());
                if !req.apply(partitions, &mut event.unexpected_partition_indexes) {
                    return false;
                }
                summary.unexpected_partitions += event.unexpected_partition_indexes.len();
            }
        }
        true
    }
}

impl Request {
    fn apply(&mut self, replies: &[Reply], unexpected: &mut Vec<usize>) -> bool {
        let mut expected: BTreeMap<_, _> = self
            .partitions
            .iter_mut()
            .map(|p| ((p.topic_index, p.partition), p))
            .collect();
        let mut errors = 0;
        for (i, reply) in replies.iter().enumerate() {
            let Some(p) = expected.remove(&(reply.topic_index, reply.partition)) else {
                unexpected.push(i);
                continue;
            };
            if reply.record_error_count.is_some_and(|n| n > p.record_count) {
                return false;
            }
            p.response_partition_index = Some(i);
            if reply.error_code == 0 {
                p.outcome = PartitionOutcome::Acknowledged;
            } else {
                // Record error details name offenders, not a count of
                // accepted siblings or a count of permanently lost records.
                p.error = Some(BrokerError::from_code(reply.error_code));
                p.outcome = PartitionOutcome::Error;
                errors += 1;
            }
        }
        self.outcome = if !expected.is_empty() || !unexpected.is_empty() {
            Outcome::Incomplete
        } else if errors == 0 {
            Outcome::Acknowledged
        } else if errors == replies.len() {
            Outcome::AllErrors
        } else {
            Outcome::PartialSuccess
        };
        true
    }

    pub(super) fn unresolved(&self) -> bool {
        matches!(
            self.outcome,
            Outcome::Pending | Outcome::Ambiguous | Outcome::TimedOut | Outcome::Incomplete
        ) || self.partitions.iter().any(|p| p.retry_issue.is_some())
    }
}
