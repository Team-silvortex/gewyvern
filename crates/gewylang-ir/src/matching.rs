//! Window-local matchers over host-supplied keys. No packet parsing or clock.
use crate::{EventTime, TimingCollector};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use gewylang_contract::{OverflowPolicy, RetryPolicy, TransactionPolicy};

pub const MAX_KEYS: usize = 64;

/// Stages outside the requested subsequence do not advance it.
pub fn ordered_phases<'a>(
    mut stages: impl Iterator<Item = &'a str>,
    phases: &[impl AsRef<str>],
) -> bool {
    phases.len() >= 2
        && phases
            .iter()
            .all(|phase| stages.any(|name| name == phase.as_ref()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Pending,
    Complete,
    LimitExceeded,
}

/// The first phase restarts just that key. Interleaved keys cannot advance it.
pub struct KeyedSequence<'a, P, K, T, Trace = ()> {
    phases: &'a [P],
    cursors: BTreeMap<K, Cursor<T, Trace>>,
}

struct Cursor<T, Trace> {
    next: usize,
    last: T,
    trace: Trace,
    reversed: bool,
}

impl<'a, P: AsRef<str>, K: Ord, T: Ord> KeyedSequence<'a, P, K, T> {
    pub fn new(phases: &'a [P]) -> Self {
        Self {
            phases,
            cursors: BTreeMap::new(),
        }
    }

    pub fn observe(&mut self, key: K, at: T, phase: &str) -> Progress {
        self.advance(key, at, phase, |_, _| {}).0
    }
}

impl<'a, P: AsRef<str>, K: Ord, T: Ord, Trace: Default> KeyedSequence<'a, P, K, T, Trace> {
    fn advance(
        &mut self,
        key: K,
        at: T,
        phase: &str,
        record: impl FnOnce(&mut Trace, &T),
    ) -> (Progress, Option<Trace>) {
        if self.phases.len() < 2 {
            return (Progress::Pending, None);
        }
        if phase == self.phases[0].as_ref() {
            if self.cursors.len() >= MAX_KEYS && !self.cursors.contains_key(&key) {
                return (Progress::LimitExceeded, None);
            }
            let mut trace = Trace::default();
            record(&mut trace, &at);
            self.cursors.insert(
                key,
                Cursor {
                    next: 1,
                    last: at,
                    trace,
                    reversed: false,
                },
            );
        } else if let Some(cursor) = self.cursors.get_mut(&key)
            && self.phases[cursor.next].as_ref() == phase
        {
            if at < cursor.last {
                cursor.reversed = true;
                return (Progress::Pending, None);
            }
            cursor.reversed = false;
            record(&mut cursor.trace, &at);
            cursor.next += 1;
            if cursor.next == self.phases.len() {
                return (
                    Progress::Complete,
                    self.cursors.remove(&key).map(|c| c.trace),
                );
            }
            cursor.last = at;
        }
        (Progress::Pending, None)
    }
}

impl<'a, P: AsRef<str>, K: Ord, T: EventTime> KeyedSequence<'a, P, K, T, Vec<T>> {
    pub fn timed(phases: &'a [P]) -> Self {
        Self {
            phases,
            cursors: BTreeMap::new(),
        }
    }

    pub fn observe_timed(
        &mut self,
        key: K,
        at: T,
        phase: &str,
        timing: &mut TimingCollector<T>,
    ) -> Progress {
        let (progress, path) = self.advance(key, at, phase, |trace, at| trace.push(*at));
        if let Some(times) = path {
            timing.complete(&times);
        }
        progress
    }

    pub fn finish_timing(self, timing: &mut TimingCollector<T>) {
        for cursor in self.cursors.into_values() {
            if cursor.reversed {
                timing.invalid_clock();
            } else if let Some(first) = cursor.trace.first() {
                timing.unanswered(*first);
            }
        }
    }
}

/// Ambiguous keys remain quarantined until the retained window is discarded.
/// A coalesced retry preserves the original timestamp and request metadata.
pub struct Transactions<K, T, R> {
    policy: TransactionPolicy,
    pending: BTreeMap<K, Option<Request<T, R>>>,
    admission_closed: bool,
}

pub(crate) struct Request<T, R> {
    pub(crate) sent: T,
    pub(crate) value: R,
    pub(crate) repeated: bool,
    reversed: bool,
}

impl<K: Ord, T: Ord, R> Transactions<K, T, R> {
    pub fn new(policy: impl Into<TransactionPolicy>) -> Self {
        Self {
            policy: policy.into(),
            pending: BTreeMap::new(),
            admission_closed: false,
        }
    }

    /// Drain known keys after a gap. A later start on an untracked key
    /// could be a retry of a request that was not admitted.
    pub fn close_admission(&mut self) {
        self.admission_closed = true;
    }

    /// After LimitExceeded, continue feeding observations only while draining.
    pub fn is_draining(&self) -> bool {
        self.admission_closed
    }

    #[must_use]
    pub fn request(&mut self, key: K, at: T, request: R) -> Progress {
        if let Some(slot) = self.pending.get_mut(&key) {
            if self.policy.retry == RetryPolicy::Ambiguous {
                *slot = None;
            } else if let Some(request) = slot {
                request.repeated = true;
            }
        } else if !self.admission_closed && self.pending.len() < MAX_KEYS {
            self.pending.insert(
                key,
                Some(Request {
                    sent: at,
                    value: request,
                    repeated: false,
                    reversed: false,
                }),
            );
        } else {
            if self.policy.overflow == OverflowPolicy::DrainKnown {
                self.close_admission();
            }
            return Progress::LimitExceeded;
        }
        Progress::Pending
    }

    /// Only a matching response consumes a request. The host can then decide
    /// whether this result is the particular outcome selected by a rule.
    pub fn reply(&mut self, key: &K, at: T, answers: impl FnOnce(&R) -> bool) -> Option<R> {
        self.take_reply(key, at, answers)
            .map(|request| request.value)
    }

    pub(crate) fn take_reply(
        &mut self,
        key: &K,
        at: T,
        answers: impl FnOnce(&R) -> bool,
    ) -> Option<Request<T, R>> {
        let request = self.pending.get_mut(key)?.as_mut()?;
        if request.sent > at {
            request.reversed = true;
            return None;
        }
        if !answers(&request.value) {
            return None;
        }
        self.pending.remove(key)?
    }
}

impl<K: Ord, T: EventTime, R> Transactions<K, T, R> {
    pub fn reply_timed(&mut self, key: &K, at: T, timing: &mut TimingCollector<T>) -> bool {
        let Some(request) = self.take_reply(key, at, |_| true) else {
            return false;
        };
        if request.repeated {
            timing.coalesced();
        } else {
            timing.complete(&[request.sent, at]);
        }
        true
    }

    pub fn finish_timing(self, timing: &mut TimingCollector<T>) {
        self.finish_with(timing, |timer, sent, _| timer.unanswered(sent));
    }

    pub(crate) fn finish_with(
        self,
        timing: &mut TimingCollector<T>,
        mut unanswered: impl FnMut(&mut TimingCollector<T>, T, R),
    ) {
        if self.is_draining() {
            timing.truncate();
        }
        for slot in self.pending.into_values() {
            match slot {
                None => timing.ambiguous(),
                Some(request) if request.repeated => timing.coalesced(),
                Some(request) if request.reversed => timing.invalid_clock(),
                Some(request) => unanswered(timing, request.sent, request.value),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Progress::*;

    #[test]
    fn sequence_is_ordered_and_key_local() {
        let phases = ["a", "b", "c"];
        assert!(ordered_phases(["a", "x", "b", "c"].into_iter(), &phases));
        assert!(!ordered_phases(["b", "a", "c"].into_iter(), &phases));
        let mut s = KeyedSequence::new(&phases);
        for (k, t, phase) in [
            (1, 3, "a"),
            (2, 4, "b"),
            (1, 2, "b"),
            (1, 5, "c"),
            (1, 6, "b"),
            (1, 7, "a"),
            (1, 8, "c"),
            (1, 9, "b"),
        ] {
            assert_eq!(s.observe(k, t, phase), Pending);
        }
        assert_eq!(s.observe(1, 9, "c"), Complete);
        assert_eq!(s.observe(1, 10, "c"), Pending);
    }

    #[test]
    fn keyed_retry_and_reply_consumption() {
        for retry in [RetryPolicy::Coalesce, RetryPolicy::Ambiguous] {
            let mut tx = Transactions::new(retry);
            assert_eq!(tx.reply(&1, 1, |_| true), None);
            assert_eq!(tx.request(1, 3, "first"), Pending);
            assert_eq!(tx.request(2, 4, "other"), Pending);
            assert_eq!(tx.reply(&1, 2, |_| true), None);
            assert_eq!(tx.reply(&1, 4, |_| false), None);
            assert_eq!(tx.request(1, 5, "retry"), Pending);
            assert_eq!(tx.reply(&2, 6, |_| true), Some("other"));
            let want = (retry == RetryPolicy::Coalesce).then_some("first");
            assert_eq!(tx.reply(&1, 7, |_| true), want);
            assert_eq!(tx.reply(&1, 8, |_| true), None);
            assert_eq!(tx.request(2, 9, "next"), Pending);
            assert_eq!(tx.reply(&2, 10, |_| true), Some("next"));
        }
    }

    #[test]
    fn closing_admission_preserves_retry_policy_and_never_reopens_a_freed_slot() {
        for policy in [RetryPolicy::Ambiguous, RetryPolicy::Coalesce] {
            let mut tx = Transactions::new(policy);
            assert_eq!(tx.request(1, 1, "first"), Pending);
            assert_eq!(tx.request(2, 2, "other"), Pending);
            tx.close_admission();
            assert_eq!(tx.request(1, 3, "retry"), Pending);
            assert_eq!(tx.reply(&2, 4, |_| true), Some("other"));
            assert_eq!(tx.request(3, 5, "later"), LimitExceeded);
            assert_eq!(tx.request(2, 6, "reuse"), LimitExceeded);
            let expected = (policy == RetryPolicy::Coalesce).then_some("first");
            assert_eq!(tx.reply(&1, 7, |_| true), expected);
        }
    }

    #[test]
    fn drain_known_closes_only_on_the_first_new_key_beyond_capacity() {
        for retry in [RetryPolicy::Coalesce, RetryPolicy::Ambiguous] {
            let mut tx = Transactions::new(TransactionPolicy {
                retry,
                overflow: OverflowPolicy::DrainKnown,
            });
            for key in 0..MAX_KEYS {
                assert_eq!(tx.request(key, 1, ()), Pending);
            }
            assert_eq!(tx.request(0, 2, ()), Pending);
            assert!(!tx.is_draining());
            assert_eq!(tx.reply(&1, 3, |_| true), Some(()));
            assert_eq!(tx.request(MAX_KEYS, 4, ()), Pending);
            assert_eq!(tx.request(MAX_KEYS + 1, 5, ()), LimitExceeded);
            assert!(tx.is_draining());
            assert_eq!(tx.reply(&MAX_KEYS, 6, |_| true), Some(()));
            assert_eq!(tx.request(MAX_KEYS, 7, ()), LimitExceeded);
            assert_eq!(tx.request(2, 8, ()), Pending);
            let expected = (retry == RetryPolicy::Coalesce).then_some(());
            assert_eq!(tx.reply(&2, 9, |_| true), expected);
        }
    }

    #[test]
    fn capacity_is_not_an_eviction_policy() {
        let mut tx = Transactions::new(RetryPolicy::Ambiguous);
        let mut seq = KeyedSequence::new(&["a", "b"]);
        for key in 0..64 {
            assert_eq!(tx.request(key, 1, ()), Pending);
            assert_eq!(seq.observe(key, 1, "a"), Pending);
        }
        assert_eq!(tx.request(64, 2, ()), LimitExceeded);
        assert!(!tx.is_draining());
        assert_eq!(seq.observe(64, 2, "a"), LimitExceeded);
        assert_eq!(tx.reply(&0, 3, |_| true), Some(()));
        assert_eq!(seq.observe(0, 3, "b"), Complete);
        assert_eq!(tx.request(64, 4, ()), Pending);
        assert_eq!(seq.observe(64, 4, "a"), Pending);
    }
}
