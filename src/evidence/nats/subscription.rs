use super::exchange::Scan;
use super::policy::Binding;
use super::{Frame, Issue, Links, Position, Subject, Subscription, SubscriptionState};

pub(super) enum Change<'a> {
    Deliver(&'a Subject),
    Unsubscribe(Option<u32>),
}

impl Scan<'_> {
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
        let slot = self.indexes.slot_sids(at.connection_index, *sid);
        let subs = &mut self.summary.subscriptions;
        let prior = slot.index().map(|i| &mut subs[i]);
        let action = self.policy.subscribe(prior.as_deref(), *epoch);
        // A replacement needs a fresh epoch even if a collision rule is missing.
        if action.bind == Binding::Replace && prior.as_ref().is_some_and(|s| *epoch <= s.epoch) {
            links.issues.push(Issue::RetiredSubscription);
            return;
        }
        links.issues.extend(action.issue);
        if let (Some(s), Some(state)) = (prior, action.subscription) {
            s.state = state;
        }
        links.subscription_index = slot.begin(action, subs, || Subscription {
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

    // A delivery can consume the subscription limit even without a matching PUB.
    pub(super) fn advance(
        &mut self,
        at: Position,
        sid: u32,
        epoch: u32,
        change: Change<'_>,
    ) -> Result<usize, Issue> {
        let i = self
            .indexes
            .slot_sids(at.connection_index, sid)
            .index()
            .ok_or(Issue::UnknownSid)?;
        let sub = &mut self.summary.subscriptions[i];
        if sub.epoch != epoch || sub.state != SubscriptionState::Active {
            return Err(Issue::RetiredSubscription);
        }
        let cancel = matches!(change, Change::Unsubscribe(None));
        match change {
            Change::Deliver(subject) => {
                if !sub.filter.matches(subject) {
                    return Err(Issue::FilterMismatch);
                }
                sub.delivery_orders.push(at.order);
            }
            Change::Unsubscribe(limit) => sub.max_messages = limit,
        }
        if let Some(state) = self.policy.advance(sub, cancel).subscription {
            sub.state = state;
            sub.end_order = Some(at.order);
        }
        Ok(i)
    }
}
