//! Generated indexes hold opaque aliases locally. Rules see only validated facts.
use super::{Publish, Request, Subject, Subscription};
use gewyvern_evidence::machine;

type Subscriptions = Vec<Subscription>;
type Publishes = Vec<Publish>;
type Requests = Vec<Request>;

machine::policy! {
    fn sizes(&self, payload: u32, header: Option<u16>)
        => (Stage::Message, Some(payload.into()), None) {
        Fact::Header => header.is_some(),
        _ => false,
    }

    fn association(&self, state: Outcome) => (Stage::Link, None, Some(state)) { _ => false }
    fn receipt(&self, state: Outcome) => (Stage::Receipt, None, Some(state)) { _ => false }

    fn resolve(&self, explicit: bool, reused: bool) => (Stage::Resolve, None, None) {
        Fact::Explicit => explicit,
        Fact::Reused => reused,
        _ => false,
    }

    fn subscribe(&self, old: Option<&Subscription>, epoch: u32) => (Stage::Subscribe, None, None) {
        Fact::Older => old.is_some_and(|s| epoch < s.epoch),
        Fact::SameEpoch => old.is_some_and(|s| epoch == s.epoch),
        Fact::Active => old.is_some_and(|s| s.state == SubscriptionState::Active),
        _ => false,
    }

    fn advance(&self, sub: &Subscription, cancel: bool) => (Stage::Advance, None, None) {
        Fact::Cancel => cancel,
        Fact::Exhausted => sub.max_messages.is_some_and(|n| sub.delivery_orders.len() >= n as usize),
        _ => false,
    }

    fn claim(&self, duplicate: bool, group_taken: Option<bool>, notification: bool)
        => (Stage::Claim, None, None) {
        Fact::Duplicate => duplicate,
        Fact::Queued => group_taken.is_some(),
        Fact::GroupTaken => group_taken == Some(true),
        Fact::Delivery => !notification,
        _ => false,
    }

    fn finish(&self, request: &Request, source: &Publish, notification: bool)
        => (Stage::Finish, None, Some(request.outcome)) {
        Fact::Timeout => !notification,
        Fact::Notification => notification,
        Fact::Undelivered => source.delivery_orders.is_empty(),
        Fact::NoResponse => request.response_publish_orders.is_empty(),
        _ => false,
    }
}

impl Policy {
    pub(super) fn message(&self, totals: &mut Counts, payload: u32, header: Option<u16>) {
        totals.apply(self.sizes(payload, header));
        totals.messages += 1;
        totals.payload_bytes += u64::from(payload);
        totals.header_bytes += u64::from(header.unwrap_or(0));
    }

    pub(super) fn link(&self, state: Outcome) -> Result<(), Issue> {
        (self.association(state).mark == Some(Mark::Link))
            .then_some(())
            .ok_or(Issue::ConflictingTerminal)
    }
}

#[cfg(test)]
mod tests;
