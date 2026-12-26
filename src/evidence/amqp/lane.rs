//! Each channel lifetime has two independent tag spaces. One ACK can
//! settle many requests, but each request can be settled only once.
use super::{Event, Issue, Operation, Outcome, Request, Tag};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Lane {
    pending: BTreeMap<Tag, usize>,
    // Keep tombstones for exact duplicate / no-ack diagnostics. Only
    // pending entries participate in a range, never the tombstones.
    unavailable: BTreeMap<Tag, Issue>,
    last: Option<Tag>,
}

impl Lane {
    pub fn track(&mut self, tag: Tag, index: usize, requests: &mut [Request], event: &mut Event) {
        if self.last.is_some_and(|last| tag <= last) {
            let reason = if let Some(old) = self.pending.remove(&tag) {
                requests[old].outcome = Outcome::Ambiguous;
                Issue::DuplicateTag
            } else if self.unavailable.contains_key(&tag) {
                Issue::DuplicateTag
            } else {
                Issue::NonMonotonicTag
            };
            self.unavailable.insert(tag, Issue::AmbiguousTag);
            requests[index].outcome = Outcome::Ambiguous;
            event.issues.push(reason);
            return;
        }
        self.last = Some(tag);
        match requests[index].outcome {
            Outcome::Pending => {
                self.pending.insert(tag, index);
            }
            Outcome::AutoAck => {
                self.unavailable.insert(tag, Issue::NoAckExpected);
            }
            _ => {
                self.unavailable.insert(tag, Issue::AmbiguousTag);
            }
        }
    }

    pub fn settle(
        &mut self,
        tag: Tag,
        multiple: bool,
        outcome: Outcome,
        requeue: Option<bool>,
        requests: &mut [Request],
        event: &mut Event,
    ) {
        // An unknown (or already settled) high tag must not silently
        // acknowledge everything below it. Zero is the client-only wildcard.
        if tag.0 != 0 && !self.pending.contains_key(&tag) {
            event.issues.push(
                self.unavailable
                    .get(&tag)
                    .copied()
                    .unwrap_or(Issue::UnknownTag),
            );
            return;
        }
        if self.pending.is_empty() {
            event.issues.push(Issue::NoOutstandingDeliveries);
            return;
        }
        let mut record = |key, index: usize| {
            self.unavailable.insert(key, Issue::AlreadySettled);
            let request = &mut requests[index];
            request.outcome = outcome;
            request.response_event_index = Some(event.event_index);
            if let Operation::Delivery {
                requeue: disposition,
                ..
            } = &mut request.operation
            {
                *disposition = requeue;
            }
            event.request_indexes.push(index);
        };
        if multiple {
            while let Some(entry) = self.pending.first_entry() {
                if tag.0 != 0 && *entry.key() > tag {
                    break;
                }
                let (key, index) = entry.remove_entry();
                record(key, index);
            }
        } else if let Some(index) = self.pending.remove(&tag) {
            record(tag, index);
        }
    }

    pub fn retire(self, requests: &mut [Request], close: Option<usize>) {
        for index in self.pending.into_values() {
            requests[index].retire(close);
        }
    }
}

impl Request {
    pub(super) fn retire(&mut self, close: Option<usize>) {
        if self.outcome == Outcome::Pending {
            self.outcome = if close.is_some() {
                Outcome::ClosedUnresolved
            } else {
                Outcome::Superseded
            };
            self.close_event_index = close;
        }
    }
}
