//! Core NATS request/reply is a publication to a reply subject, not a
//! broker acknowledgement. A response PUB and its receipt are distinct.
use super::exchange::Scan;
use super::{Issue, Links, Outcome, Position, PublishKind, Request, Subject};

impl Scan {
    pub(super) fn start_request(&mut self, inbox: &Subject) -> usize {
        let index = self.summary.requests.len();
        // Retain closed requests in the ambiguity set: a late reply must
        // not silently attach to the next request using this same inbox.
        self.inboxes
            .entry(inbox.clone())
            .and_modify(|r| *r = None)
            .or_insert(Some(index));
        self.summary.requests.push(Request {
            publish_index: self.summary.publishes.len(),
            outcome: Outcome::Pending,
            terminal_order: None,
            response_publish_orders: Vec::new(),
            no_responder_orders: Vec::new(),
            reply_orders: Vec::new(),
            late_reply_orders: Vec::new(),
        });
        index
    }

    fn request_at(&self, order: u32) -> Result<usize, Issue> {
        self.summary
            .publish_at(order)
            .map(|i| &self.summary.publishes[i])
            .filter(|p| p.kind == PublishKind::Request)
            .and_then(|p| p.request_index)
            .ok_or(Issue::UnknownRequest)
    }

    pub(super) fn response(
        &mut self,
        order: u32,
        subject: &Subject,
        explicit: Option<u32>,
    ) -> Result<usize, Issue> {
        let index = if let Some(request_order) = explicit {
            self.request_at(request_order)?
        } else {
            self.inboxes
                .get(subject)
                .ok_or(Issue::UnknownRequest)?
                .ok_or(Issue::AmbiguousInbox)?
        };
        let req = &mut self.summary.requests[index];
        if self.summary.publishes[req.publish_index]
            .reply_subject
            .as_ref()
            != Some(subject)
        {
            return Err(Issue::ReplyMismatch);
        }
        if req.outcome == Outcome::NoResponders {
            return Err(Issue::ConflictingTerminal);
        }
        req.response_publish_orders.push(order);
        Ok(index)
    }

    pub(super) fn receipt(&mut self, at: Position, publication: usize, links: &mut Links) {
        let s = &mut self.summary;
        let p = &s.publishes[publication];
        let Some(i) = p.request_index else { return };
        links.request_index = Some(i);
        let req = &mut s.requests[i];
        if req.outcome == Outcome::NoResponders {
            links.issues.push(Issue::ConflictingTerminal);
            return;
        }
        if p.kind != PublishKind::Response
            || p.first_requester_delivery_order.is_some()
            || s.publishes[req.publish_index].at.connection_index != at.connection_index
        {
            return;
        }
        s.publishes[publication].first_requester_delivery_order = Some(at.order);
        if req.outcome == Outcome::TimedOut {
            req.late_reply_orders.push(at.order);
            s.late_replies += 1;
        } else {
            req.terminal_order.get_or_insert(at.order);
            req.outcome = Outcome::Answered;
            req.reply_orders.push(at.order);
            s.replies_received += 1;
        }
    }

    pub(super) fn terminal(
        &mut self,
        at: Position,
        order: u32,
        notification: Option<(&Subject, usize)>,
        links: &mut Links,
    ) -> Result<(), Issue> {
        let i = self.request_at(order)?;
        let req = &self.summary.requests[i];
        let p = &self.summary.publishes[req.publish_index];
        if p.at.connection_index != at.connection_index {
            return Err(Issue::WrongRequester);
        }
        if let Some((subject, sub)) = notification {
            if p.reply_subject.as_ref() != Some(subject) {
                return Err(Issue::ReplyMismatch);
            }
            if !matches!(req.outcome, Outcome::Pending | Outcome::NoResponders)
                || !p.delivery_orders.is_empty()
                || !req.response_publish_orders.is_empty()
            {
                return Err(Issue::ConflictingTerminal);
            }
            self.claim(req.terminal_order.unwrap_or(at.order), sub)?;
            let req = &mut self.summary.requests[i];
            req.no_responder_orders.push(at.order);
            req.outcome = Outcome::NoResponders;
        } else {
            if req.outcome != Outcome::Pending {
                return Err(Issue::ConflictingTerminal);
            }
            self.summary.requests[i].outcome = Outcome::TimedOut;
        }
        self.summary.requests[i]
            .terminal_order
            .get_or_insert(at.order);
        links.request_index = Some(i);
        Ok(())
    }
}
