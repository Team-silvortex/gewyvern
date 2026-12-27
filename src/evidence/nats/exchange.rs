//! Correlate only a single, independently ordered routing domain.
use super::input::Trace;
use super::policy::{BoundIndexes, Mark, Policy};
use super::subscription::Change;
use super::{
    Counts, Event, ExchangeSummary, Frame, InputError, Issue, Links, Observation, Position,
    Publish, PublishKind,
};
use gewyvern_evidence::{framed::map_events, machine};

pub(super) struct Scan<'a> {
    pub(super) policy: &'a Policy,
    pub(super) summary: ExchangeSummary,
    pub(super) indexes: BoundIndexes,
}

impl Scan<'_> {
    // A status notification can fan out like a PUB. Its first observation
    // supplies the distinct order key; no synthetic publisher is added.
    pub(super) fn claim(
        &mut self,
        order: u32,
        sub: usize,
        notification: bool,
    ) -> Result<(), Issue> {
        let duplicate = !self.indexes.claim_recipients(order, sub);
        let group_taken = self.summary.subscriptions[sub]
            .queue
            .map(|group| !duplicate && !self.indexes.claim_groups(order, group));
        let action = self.policy.claim(duplicate, group_taken, notification);
        // No policy can grant a second delivery to an occupied slot.
        if action.issue.is_none() && (duplicate || group_taken == Some(true)) {
            return Err(if duplicate {
                Issue::DuplicateDelivery
            } else {
                Issue::QueueConflict
            });
        }
        self.summary.apply(action).issue.map_or(Ok(()), Err)
    }

    fn observe(&mut self, at: Position, frame: &Frame, links: &mut Links) -> Result<(), Issue> {
        match frame {
            Frame::Subscribe { .. } => self.subscribe(at, frame, links),
            Frame::Unsubscribe {
                sid,
                epoch,
                max_messages,
            } => {
                let change = Change::Unsubscribe(*max_messages);
                links.subscription_index = Some(self.advance(at, *sid, *epoch, change)?);
            }
            Frame::Publish {
                subject,
                payload_bytes,
                header_bytes,
                ..
            }
            | Frame::Response {
                subject,
                payload_bytes,
                header_bytes,
                ..
            } => {
                let (kind, inbox) = match frame {
                    Frame::Response { request_order, .. } => {
                        self.summary.responses_published += 1;
                        match self.response(at.order, subject, *request_order) {
                            Ok(i) => links.request_index = Some(i),
                            Err(issue) => links.issues.push(issue),
                        }
                        (PublishKind::Response, None)
                    }
                    Frame::Publish {
                        reply_subject: Some(inbox),
                        ..
                    } => (PublishKind::Request, Some(inbox)),
                    _ => (PublishKind::Plain, None),
                };
                let publication = Publish {
                    at,
                    kind,
                    subject: subject.clone(),
                    reply_subject: inbox.cloned(),
                    payload_bytes: *payload_bytes,
                    header_bytes: *header_bytes,
                    request_index: links.request_index,
                    delivery_orders: Vec::new(),
                    first_requester_delivery_order: None,
                };
                let i = machine::append(&mut self.summary.publishes, publication);
                links.publish_index = Some(i);
                if let Some(inbox) = inbox {
                    links.request_index = Some(self.start_request(inbox, i));
                    self.summary.publishes[i].request_index = links.request_index;
                }
            }
            Frame::Message {
                sid,
                epoch,
                subject,
                reply_subject,
                payload_bytes,
                header_bytes,
                publish_order,
            } => {
                let sub = self.advance(at, *sid, *epoch, Change::Deliver(subject))?;
                links.subscription_index = Some(sub);
                let s = &self.summary;
                let index = publish_order
                    .and_then(|order| s.publish_at(order))
                    .ok_or(Issue::MissingPublish)?;
                let p = &s.publishes[index];
                if p.subject != *subject
                    || p.reply_subject != *reply_subject
                    || p.payload_bytes != *payload_bytes
                    || p.header_bytes != *header_bytes
                {
                    return Err(Issue::PublishMismatch);
                }
                if s.subscriptions[sub].at.order >= p.at.order {
                    return Err(Issue::SubscriptionTooNew);
                }
                self.claim(p.at.order, sub, false)?;
                self.summary.publishes[index].delivery_orders.push(at.order);
                links.publish_index = Some(index);
                self.receipt(at, index, links)?;
            }
            Frame::NoResponders {
                sid,
                epoch,
                subject,
                request_order,
                ..
            } => {
                let sub = self.advance(at, *sid, *epoch, Change::Deliver(subject))?;
                links.subscription_index = Some(sub);
                if self.summary.subscriptions[sub].at.order >= *request_order {
                    return Err(Issue::SubscriptionTooNew);
                }
                self.terminal(at, *request_order, Some((subject, sub)), links)?;
            }
            Frame::Timeout { request_order } => self.terminal(at, *request_order, None, links)?,
        }
        Ok(())
    }
}

pub(super) fn scan(
    rows: Vec<Trace>,
    totals: &mut Counts,
    policy: &Policy,
) -> Result<(Vec<Observation>, ExchangeSummary), InputError> {
    let mut observations = Vec::with_capacity(rows.len());
    let mut timeline = Vec::with_capacity(rows.iter().map(|row| row.events.len()).sum());
    for (connection_index, row) in rows.into_iter().enumerate() {
        let mut previous = None;
        let events = map_events(connection_index, row.events, |event_index, marker| {
            let order = marker.order;
            if previous.is_some_and(|last| order <= last) || !marker.frame.valid() {
                return None;
            }
            previous = Some(order);
            timeline.push(Position {
                connection_index,
                event_index,
                order,
            });
            Some(Event::Exchange {
                event_index,
                marker,
                links: Links::default(),
            })
        })?;
        observations.push(Observation {
            outcome: if events.is_empty() {
                "empty"
            } else {
                "observed"
            }
            .into(),
            server_payload_segments: None,
            events,
        });
    }
    // Connection array order carries no causality. Equal order numbers
    // cannot be broken by socket, arrival time, SID or subject equality.
    timeline.sort_unstable_by_key(|at| (at.order, at.connection_index));
    let mut previous = None;
    let mut state = Scan {
        policy,
        summary: ExchangeSummary::default(),
        indexes: BoundIndexes::default(),
    };
    for at in timeline {
        if previous == Some(at.order) {
            return Err(InputError::InvalidEvent(
                at.connection_index,
                at.event_index,
            ));
        }
        previous = Some(at.order);
        let row = &mut observations[at.connection_index];
        let Event::Exchange { marker, links, .. } = &mut row.events[at.event_index] else {
            return Err(InputError::InvalidEvent(
                at.connection_index,
                at.event_index,
            ));
        };
        if let Err(issue) = state.observe(at, &marker.frame, links) {
            links.issues.push(issue);
        }
        match marker.frame {
            Frame::Message {
                payload_bytes,
                header_bytes,
                ..
            } => {
                policy.message(totals, payload_bytes, header_bytes);
                state.summary.unlinked_messages += usize::from(links.publish_index.is_none());
            }
            Frame::NoResponders { header_bytes, .. } => {
                policy.message(totals, 0, Some(header_bytes))
            }
            _ => {}
        }
        if !links.issues.is_empty() {
            state.summary.events_with_issues += 1;
            row.outcome = "gaps".into();
        }
    }
    let mut s = state.summary;
    machine::settle!(policy, s, s.requests[0..], |i, req| (req.outcome, None) => action {
        if action.mark == Some(Mark::Gap) {
            let origin = s.publishes[req.publish_index].at;
            observations[origin.connection_index].outcome = "gaps".into();
        }
    });
    Ok((observations, s))
}
