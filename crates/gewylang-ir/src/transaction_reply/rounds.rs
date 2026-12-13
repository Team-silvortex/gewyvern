//! Correlate already matched transactions. No protocol, host clock or I/O.
use super::TransactionReplies;
use crate::timing::ChainEnd;
use crate::{EventTime, Progress, TimingCollector, Transactions, matching::MAX_KEYS};
use alloc::{boxed::Box, vec::Vec};
use core::time::Duration;
use gewylang_contract::TransactionPolicy;

mod policy;
#[cfg(test)]
mod tests;

/// Host projection of one unique, opaque marker. Neither the marker nor the
/// round identifier is part of the report. Scope must bind both endpoints.
pub struct RoundMarker<'a, S> {
    pub scope: S,
    pub round_id: u64,
    pub value: &'a [u8],
}

impl<S> RoundMarker<'_, S> {
    fn usable(&self) -> bool {
        (1..=512).contains(&self.value.len())
    }
}

enum Claim<T> {
    Open,
    Pending,
    Waiting(T),
    Resolved { index: usize, sent: T, received: T },
    Ambiguous,
}

#[derive(Clone, Copy)]
enum Origin {
    First,
    Missing,
    Parent(usize),
}

struct Offer<S, T> {
    scope: S,
    marker: Box<[u8]>,
    round_id: u64,
    sent: T,
    at: T,
    origin: Origin,
    claim: Claim<T>,
}

impl<S: Eq, T> Offer<S, T> {
    fn matches(&self, marker: &RoundMarker<'_, S>) -> bool {
        self.scope == marker.scope && self.marker.as_ref() == marker.value
    }
}

struct Start<R> {
    value: R,
    origin: Origin,
}

/// A fresh matcher per flow. A source slot is never recycled within the
/// window: a later collision must invalidate even an already answered claim.
pub struct TransactionRounds<'a, M, K, T, R, S> {
    replies: &'a TransactionReplies<M>,
    pending: Transactions<K, T, (M, Start<R>)>,
    offers: Vec<Offer<S, T>>,
    truncated: bool,
}

impl<M: Copy + Eq> TransactionReplies<M> {
    pub fn rounds<K: Ord, T: EventTime, R, S: Eq>(
        &self,
        policy: impl Into<TransactionPolicy>,
    ) -> TransactionRounds<'_, M, K, T, R, S> {
        TransactionRounds {
            replies: self,
            pending: Transactions::new(policy),
            offers: Vec::new(),
            truncated: false,
        }
    }
}

impl<M: Copy + Eq, K: Ord, T: EventTime, R, S: Eq> TransactionRounds<'_, M, K, T, R, S> {
    #[must_use]
    pub fn request(
        &mut self,
        key: K,
        at: T,
        request: M,
        value: R,
        marker: Option<RoundMarker<'_, S>>,
    ) -> Progress {
        let origin = self.origin(request, at, marker);
        self.pending
            .request(key, at, (request, Start { value, origin }))
    }

    fn origin(&mut self, request: M, at: T, marker: Option<RoundMarker<'_, S>>) -> Origin {
        let (Some(marker), Some(rule)) = (marker, &self.replies.follow) else {
            return Origin::First;
        };
        if !self
            .replies
            .rows
            .iter()
            .any(|r| r.pair.0 == request && r.request == rule.next_request)
        {
            return Origin::First;
        }
        if self.truncated || !marker.usable() {
            return Origin::Missing;
        }
        let Some(i) = self.offers.iter().position(|offer| offer.matches(&marker)) else {
            // A carry-in marker is evidence that the retained window may start mid-chain.
            return Origin::Missing;
        };
        let offer = &mut self.offers[i];
        if !matches!(offer.claim, Claim::Open) || offer.round_id == marker.round_id || at < offer.at
        {
            offer.claim = Claim::Ambiguous;
            return Origin::Missing;
        }
        offer.claim = Claim::Pending;
        Origin::Parent(i)
    }

    pub fn is_draining(&self) -> bool {
        self.pending.is_draining()
    }

    pub fn resolve(
        &mut self,
        key: &K,
        at: T,
        reply: M,
        marker: Option<RoundMarker<'_, S>>,
        timer: Option<&mut TimingCollector<T>>,
    ) -> Option<R> {
        self.replies
            .resolve_with(
                &mut self.pending,
                key,
                at,
                reply,
                |index, row, sent, repeated, start| {
                    let Some(timer) = timer else { return };
                    if repeated {
                        return timer.coalesced();
                    }
                    if !timer.record_reply(index, (&row.request, &row.reply), row.rule, sent, at)
                        || self.truncated
                    {
                        return;
                    }
                    if let Origin::Parent(parent) = start.origin
                        && matches!(self.offers[parent].claim, Claim::Pending)
                    {
                        self.offers[parent].claim = Claim::Resolved {
                            index,
                            sent,
                            received: at,
                        };
                    }
                    let Some(rule) = &self.replies.follow else {
                        return;
                    };
                    if row.request != rule.request || row.reply != rule.reply {
                        return;
                    }
                    let Some(marker) = marker.filter(RoundMarker::usable) else {
                        return;
                    };
                    if let Some(offer) = self.offers.iter_mut().find(|offer| offer.matches(&marker))
                    {
                        offer.claim = Claim::Ambiguous;
                    } else if self.offers.len() == MAX_KEYS {
                        self.truncated = true;
                    } else {
                        self.offers.push(Offer {
                            scope: marker.scope,
                            marker: marker.value.into(),
                            round_id: marker.round_id,
                            sent,
                            at,
                            origin: start.origin,
                            claim: Claim::Open,
                        });
                    }
                },
            )
            .map(|start| start.value)
    }

    pub fn finish_timing(mut self, timer: &mut TimingCollector<T>) {
        let draining = self.is_draining();
        // Only the single-round matcher knows which pending starts survived
        // overlap, coalescing and reversed-clock checks.
        self.replies
            .finish_with(self.pending, timer, |sent, start| {
                if let Origin::Parent(parent) = start.origin
                    && matches!(self.offers[parent].claim, Claim::Pending)
                {
                    self.offers[parent].claim = Claim::Waiting(sent);
                }
            });
        let horizon = timer.horizon();
        let Some(report) = timer.follow_report() else {
            return;
        };
        // Missing offers could have competed for any marker in this flow.
        if draining || self.truncated {
            report.truncated = true;
            return;
        }
        let mut successors = [None; MAX_KEYS];
        for (index, offer) in self.offers.iter().enumerate() {
            if let Origin::Parent(parent) = offer.origin {
                successors[parent] = Some(index);
            }
            if matches!(offer.claim, Claim::Ambiguous) {
                report.ambiguous += 1;
            }
        }
        if let Some(policy) = report
            .chains
            .as_mut()
            .and_then(|chains| chains.policy.as_mut())
        {
            policy::classify(policy, self.replies, &self.offers, &successors, horizon);
        }
        // Resolve only after all competing claims. Parents precede children;
        // a disputed prefix may leave a valid gap but no whole-chain clock.
        let mut prefixes = Vec::with_capacity(self.offers.len());
        for (i, offer) in self.offers.iter().enumerate() {
            let Claim::Resolved {
                index,
                sent,
                received,
            } = offer.claim
            else {
                prefixes.push((None, Duration::ZERO, Duration::ZERO, 1usize));
                continue;
            };
            let (first, prior_wait, prior_max, rounds) = match offer.origin {
                Origin::First => (Some(offer.sent), Duration::ZERO, Duration::ZERO, 1),
                Origin::Missing => (None, Duration::ZERO, Duration::ZERO, 1),
                Origin::Parent(parent) => prefixes[parent],
            };
            let gap = sent.saturating_elapsed(offer.at);
            let wait_total = prior_wait.saturating_add(gap);
            let max_gap = prior_max.max(gap);
            prefixes.push((first, wait_total, max_gap, rounds + 1));
            let row = &self.replies.rows[index];
            let end = match first {
                _ if successors[i].is_some_and(|child| {
                    matches!(self.offers[child].claim, Claim::Resolved { .. })
                }) =>
                {
                    ChainEnd::Continues
                }
                None => ChainEnd::Partial,
                Some(_)
                    if self.replies.follow.as_ref().is_some_and(|rule| {
                        row.request == rule.request && row.reply == rule.reply
                    }) =>
                {
                    ChainEnd::Open
                }
                Some(start) => ChainEnd::Terminal {
                    total: received.saturating_elapsed(start),
                    wait_total,
                    max_gap,
                },
            };
            timer.record_link(&row.reply, rounds + 1, gap, end);
        }
    }
}
