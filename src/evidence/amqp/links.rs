//! Optional links supplied by an independent observer. Neither Basic.Return
//! nor the redelivered bit supplies the missing message identity.
use super::{Event, Issue, Operation, Outcome, Position, Request};

// Requests are appended in (connection, event) order. Only explicit links
// need a lookup; use that order rather than indexing every observed request.
fn lookup(requests: &[Request], at: Position) -> Option<usize> {
    requests.binary_search_by_key(&at, |r| r.request_at).ok()
}

impl Event {
    pub(super) fn start(
        &mut self,
        at: Position,
        requests: &mut Vec<Request>,
        operation: Operation,
        outcome: Outcome,
    ) -> usize {
        let index = requests.len();
        requests.push(Request {
            request_at: at,
            channel: self.marker.channel,
            epoch: self.marker.epoch,
            operation,
            outcome,
            response_event_index: None,
            close_event_index: None,
        });
        self.request_indexes.push(index);
        index
    }

    pub(super) fn returned(
        &mut self,
        at: Position,
        requests: &mut [Request],
        publish_event_index: Option<usize>,
    ) {
        let index = publish_event_index
            .and_then(|event_index| lookup(requests, Position { event_index, ..at }));
        if let Some(i) = index
            && let r = &mut requests[i]
            && r.channel == self.marker.channel
            && r.epoch == self.marker.epoch
            // A separate return reference survives missing or conflicting
            // publisher sequence metadata. It still must precede a confirm.
            && r.response_event_index.is_none()
            && let Operation::Publish {
                mandatory: true,
                return_event_index,
                ..
            } = &mut r.operation
            && return_event_index.is_none()
        {
            *return_event_index = Some(at.event_index);
            self.request_indexes.push(i);
        } else {
            self.issues.push(Issue::UnlinkedReturn);
        }
    }

    pub(super) fn redelivery(&mut self, parent: Position, index: usize, requests: &mut [Request]) {
        let (earlier, current) = requests.split_at_mut(index);
        let Some(old) = lookup(earlier, parent) else {
            self.issues.push(Issue::InvalidRedeliveryLink);
            return;
        };
        let Operation::Delivery {
            requeue: Some(true),
            redelivered_as_request_index,
            ..
        } = &mut earlier[old].operation
        else {
            self.issues.push(Issue::InvalidRedeliveryLink);
            return;
        };
        if redelivered_as_request_index.is_some() {
            self.issues.push(Issue::RepeatedRedeliveryLink);
        } else if let Operation::Delivery {
            redelivery_of_request_index,
            ..
        } = &mut current[0].operation
        {
            *redelivered_as_request_index = Some(index);
            *redelivery_of_request_index = Some(old);
        }
    }
}
