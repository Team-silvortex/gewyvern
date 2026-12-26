//! Correlate only a single, independently ordered routing domain.
use super::super::framed::map_events;
use super::input::Trace;
use super::{
    Counts, Event, ExchangeSummary, Frame, InputError, Issue, Links, Observation, Outcome,
    Position, Publish, PublishKind, Subject,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Scan {
    pub(super) summary: ExchangeSummary,
    pub(super) sids: BTreeMap<(usize, u32), usize>,
    pub(super) inboxes: BTreeMap<Subject, Option<usize>>,
    recipients: BTreeSet<(u32, usize)>,
    groups: BTreeSet<(u32, u32)>,
}

impl Scan {
    fn publish(&mut self, at: Position, frame: &Frame, links: &mut Links) {
        let (kind, subject, reply_subject, payload_bytes, header_bytes) = match frame {
            Frame::Publish {
                subject,
                reply_subject,
                payload_bytes,
                header_bytes,
            } => {
                let kind = if let Some(inbox) = reply_subject {
                    links.request_index = Some(self.start_request(inbox));
                    PublishKind::Request
                } else {
                    PublishKind::Plain
                };
                (
                    kind,
                    subject,
                    reply_subject.clone(),
                    *payload_bytes,
                    *header_bytes,
                )
            }
            Frame::Response {
                subject,
                request_order,
                payload_bytes,
                header_bytes,
            } => {
                self.summary.responses_published += 1;
                match self.response(at.order, subject, *request_order) {
                    Ok(i) => links.request_index = Some(i),
                    Err(issue) => links.issues.push(issue),
                }
                (
                    PublishKind::Response,
                    subject,
                    None,
                    *payload_bytes,
                    *header_bytes,
                )
            }
            _ => return,
        };
        links.publish_index = Some(self.summary.publishes.len());
        self.summary.publishes.push(Publish {
            at,
            kind,
            subject: subject.clone(),
            reply_subject,
            payload_bytes,
            header_bytes,
            request_index: links.request_index,
            delivery_orders: Vec::new(),
            first_requester_delivery_order: None,
        });
    }

    fn delivery(&mut self, at: Position, frame: &Frame, sub: usize) -> Result<usize, Issue> {
        let Frame::Message {
            subject,
            reply_subject,
            payload_bytes,
            header_bytes,
            publish_order,
            ..
        } = frame
        else {
            return Err(Issue::MissingPublish);
        };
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
        let recipient = &s.subscriptions[sub];
        if recipient.at.order >= p.at.order {
            return Err(Issue::SubscriptionTooNew);
        }
        let queued = recipient.queue.is_some();
        let order = p.at.order;
        self.claim(order, sub)?;
        if queued {
            self.summary.queue_deliveries += 1;
        } else {
            self.summary.ordinary_deliveries += 1;
        }
        self.summary.publishes[index].delivery_orders.push(at.order);
        Ok(index)
    }

    // A status notification can fan out like a PUB. Its first observation
    // supplies the distinct order key; no synthetic publisher is added.
    pub(super) fn claim(&mut self, order: u32, sub: usize) -> Result<(), Issue> {
        if !self.recipients.insert((order, sub)) {
            self.summary.duplicate_deliveries += 1;
            return Err(Issue::DuplicateDelivery);
        }
        if let Some(group) = self.summary.subscriptions[sub].queue
            && !self.groups.insert((order, group))
        {
            self.summary.queue_conflicts += 1;
            return Err(Issue::QueueConflict);
        }
        Ok(())
    }

    fn observe(&mut self, at: Position, frame: &Frame, links: &mut Links) -> Result<(), Issue> {
        match frame {
            Frame::Subscribe { .. } => self.subscribe(at, frame, links),
            Frame::Unsubscribe {
                sid,
                epoch,
                max_messages,
            } => self.unsubscribe(at, *sid, *epoch, *max_messages, links),
            Frame::Publish { .. } | Frame::Response { .. } => self.publish(at, frame, links),
            Frame::Message {
                sid,
                epoch,
                subject,
                ..
            } => {
                let sub = self.recipient(at, *sid, *epoch, subject)?;
                links.subscription_index = Some(sub);
                let index = self.delivery(at, frame, sub)?;
                links.publish_index = Some(index);
                self.receipt(at, index, links);
            }
            Frame::NoResponders {
                sid,
                epoch,
                subject,
                request_order,
                ..
            } => {
                let sub = self.recipient(at, *sid, *epoch, subject)?;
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
    let mut state = Scan::default();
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
                totals.record(payload_bytes, header_bytes);
                state.summary.unlinked_messages += usize::from(links.publish_index.is_none());
            }
            Frame::NoResponders { header_bytes, .. } => totals.record(0, Some(header_bytes)),
            _ => {}
        }
        if !links.issues.is_empty() {
            state.summary.events_with_issues += 1;
            row.outcome = "gaps".into();
        }
    }
    let mut s = state.summary;
    for req in &s.requests {
        match req.outcome {
            Outcome::Pending => {
                s.pending += 1;
                let origin = s.publishes[req.publish_index].at;
                observations[origin.connection_index].outcome = "gaps".into();
            }
            Outcome::Answered => s.answered += 1,
            Outcome::TimedOut => s.timed_out += 1,
            Outcome::NoResponders => s.no_responders += 1,
        }
    }
    Ok((observations, s))
}
