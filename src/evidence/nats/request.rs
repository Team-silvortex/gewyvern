//! Core NATS request/reply is a publication to a reply subject, not a
//! broker acknowledgement. A response PUB and its receipt are distinct.
use super::exchange::Scan;
use super::policy::{Mark, Scope};
use super::{Issue, Links, Position, PublishKind, Request, Subject};

impl Scan<'_> {
    pub(super) fn start_request(&mut self, inbox: &Subject, publish_index: usize) -> usize {
        let request = Request {
            publish_index,
            ..Request::default()
        };
        // Retain closed requests in the ambiguity set: a late reply must
        // not silently attach to the next request using this same inbox.
        self.indexes
            .bind_inboxes(inbox, &mut self.summary.requests, request)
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
        let inbox = if explicit.is_none() {
            self.indexes.lookup_inboxes(subject)
        } else {
            None
        };
        let action = self.policy.resolve(explicit.is_some(), inbox == Some(None));
        let index = match (action.scope, explicit) {
            (Some(Scope::RequestOrder), Some(order)) => self.request_at(order)?,
            (Some(Scope::TimelineInbox), None) => inbox.flatten().ok_or(Issue::UnknownRequest)?,
            _ => return Err(action.issue.unwrap_or(Issue::UnknownRequest)),
        };
        let req = &mut self.summary.requests[index];
        let source = &self.summary.publishes[req.publish_index];
        if source.reply_subject.as_ref() != Some(subject) {
            return Err(Issue::ReplyMismatch);
        }
        self.policy.link(req.outcome)?;
        req.response_publish_orders.push(order);
        Ok(index)
    }

    pub(super) fn receipt(
        &mut self,
        at: Position,
        publication: usize,
        links: &mut Links,
    ) -> Result<(), Issue> {
        let s = &mut self.summary;
        let p = &s.publishes[publication];
        let Some(i) = p.request_index else {
            return Ok(());
        };
        links.request_index = Some(i);
        let req = &mut s.requests[i];
        self.policy.link(req.outcome)?;
        if p.kind != PublishKind::Response
            || p.first_requester_delivery_order.is_some()
            || s.publishes[req.publish_index].at.connection_index != at.connection_index
        {
            return Ok(());
        }
        s.publishes[publication].first_requester_delivery_order = Some(at.order);
        let action = self.policy.receipt(req.outcome);
        if action.mark == Some(Mark::Late) {
            req.late_reply_orders.push(at.order);
        } else if action.project(&mut req.outcome) {
            req.terminal_order.get_or_insert(at.order);
            req.reply_orders.push(at.order);
        }
        s.apply(action);
        Ok(())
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
        if let Some((subject, _)) = notification
            && p.reply_subject.as_ref() != Some(subject)
        {
            return Err(Issue::ReplyMismatch);
        }
        let next = self
            .policy
            .finish(req, p, notification.is_some())
            .next
            .ok_or(Issue::ConflictingTerminal)?;
        if let Some((_, sub)) = notification {
            self.claim(req.terminal_order.unwrap_or(at.order), sub, true)?;
            self.summary.requests[i].no_responder_orders.push(at.order);
        }
        let req = &mut self.summary.requests[i];
        req.outcome = next;
        req.terminal_order.get_or_insert(at.order);
        links.request_index = Some(i);
        Ok(())
    }
}
