use super::exchange::Scan;
use super::{Frame, Issue, Links, Position, Subject, Subscription, SubscriptionState};

impl Scan {
    pub(super) fn subscribe(&mut self, at: Position, frame: &Frame, links: &mut Links) {
        let Frame::Subscribe {
            sid,
            epoch,
            filter,
            queue,
        } = frame
        else {
            return;
        };
        let key = (at.connection_index, *sid);
        let subs = &mut self.summary.subscriptions;
        if let Some(&i) = self.sids.get(&key) {
            let old = &mut subs[i];
            if *epoch < old.epoch {
                links.issues.push(Issue::RetiredSubscription);
                return;
            }
            if *epoch == old.epoch {
                if old.state == SubscriptionState::Active {
                    old.state = SubscriptionState::Ambiguous;
                }
                links.issues.push(Issue::ReusedSid);
                return;
            }
            if old.state == SubscriptionState::Active {
                old.state = SubscriptionState::Superseded;
                links.issues.push(Issue::MissingUnsubscribe);
            }
        }
        self.sids.insert(key, subs.len());
        links.subscription_index = Some(subs.len());
        subs.push(Subscription {
            at,
            sid: *sid,
            epoch: *epoch,
            filter: filter.clone(),
            queue: *queue,
            state: SubscriptionState::Active,
            max_messages: None,
            end_order: None,
            delivery_orders: Vec::new(),
        });
    }

    fn active(&self, connection: usize, sid: u32, epoch: u32) -> Result<usize, Issue> {
        let &index = self.sids.get(&(connection, sid)).ok_or(Issue::UnknownSid)?;
        let sub = &self.summary.subscriptions[index];
        if sub.epoch != epoch || sub.state != SubscriptionState::Active {
            return Err(Issue::RetiredSubscription);
        }
        Ok(index)
    }

    pub(super) fn unsubscribe(
        &mut self,
        at: Position,
        sid: u32,
        epoch: u32,
        limit: Option<u32>,
        links: &mut Links,
    ) {
        match self.active(at.connection_index, sid, epoch) {
            Err(issue) => links.issues.push(issue),
            Ok(i) => {
                links.subscription_index = Some(i);
                let sub = &mut self.summary.subscriptions[i];
                sub.max_messages = limit;
                if limit.is_some() {
                    sub.check_limit(at.order);
                } else {
                    sub.state = SubscriptionState::Unsubscribed;
                    sub.end_order = Some(at.order);
                }
            }
        }
    }

    // The SID and subject can identify a recipient even when the independent
    // publication reference is absent. Keep these two edges separate.
    pub(super) fn recipient(
        &mut self,
        at: Position,
        sid: u32,
        epoch: u32,
        subject: &Subject,
    ) -> Result<usize, Issue> {
        let i = self.active(at.connection_index, sid, epoch)?;
        let sub = &mut self.summary.subscriptions[i];
        if !sub.filter.matches(subject) {
            return Err(Issue::FilterMismatch);
        }
        sub.delivery_orders.push(at.order);
        sub.check_limit(at.order);
        Ok(i)
    }
}

impl Subscription {
    fn check_limit(&mut self, order: u32) {
        if self
            .max_messages
            .is_some_and(|n| self.delivery_orders.len() >= n as usize)
        {
            self.state = SubscriptionState::LimitReached;
            self.end_order = Some(order);
        }
    }
}
