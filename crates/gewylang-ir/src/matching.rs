//! Window-local matchers over host-supplied keys. No packet parsing or clock.
use crate::TimingCollector;
use gewylang_contract::RetryPolicy;
use std::collections::BTreeMap;
use std::time::SystemTime;

pub(crate) const MAX_KEYS: usize = 64;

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

impl<'a, P: AsRef<str>, K: Ord> KeyedSequence<'a, P, K, SystemTime, Vec<SystemTime>> {
    pub fn timed(phases: &'a [P]) -> Self {
        Self {
            phases,
            cursors: BTreeMap::new(),
        }
    }

    pub fn observe_timed(
        &mut self,
        key: K,
        at: SystemTime,
        phase: &str,
        timing: &mut TimingCollector,
    ) -> Progress {
        let (progress, path) = self.advance(key, at, phase, |trace, at| trace.push(*at));
        if let Some(times) = path {
            timing.complete(&times);
        }
        progress
    }

    pub fn finish_timing(self, timing: &mut TimingCollector) {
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
    retry: RetryPolicy,
    pending: BTreeMap<K, Option<Request<T, R>>>,
}

struct Request<T, R> {
    sent: T,
    value: R,
    repeated: bool,
    reversed: bool,
}

impl<K: Ord, T: Ord, R> Transactions<K, T, R> {
    pub fn new(retry: RetryPolicy) -> Self {
        Self {
            retry,
            pending: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn request(&mut self, key: K, at: T, request: R) -> Progress {
        if let Some(slot) = self.pending.get_mut(&key) {
            if self.retry == RetryPolicy::Ambiguous {
                *slot = None;
            } else if let Some(request) = slot {
                request.repeated = true;
            }
        } else if self.pending.len() < MAX_KEYS {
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

    fn take_reply(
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

impl<K: Ord> Transactions<K, SystemTime, ()> {
    pub fn reply_timed(&mut self, key: &K, at: SystemTime, timing: &mut TimingCollector) -> bool {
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

    pub fn finish_timing(self, timing: &mut TimingCollector) {
        for slot in self.pending.into_values() {
            match slot {
                None => timing.ambiguous(),
                Some(request) if request.repeated => timing.coalesced(),
                Some(request) if request.reversed => timing.invalid_clock(),
                Some(request) => timing.unanswered(request.sent),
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
    fn capacity_is_not_an_eviction_policy() {
        let mut tx = Transactions::new(RetryPolicy::Ambiguous);
        let mut seq = KeyedSequence::new(&["a", "b"]);
        for key in 0..64 {
            assert_eq!(tx.request(key, 1, ()), Pending);
            assert_eq!(seq.observe(key, 1, "a"), Pending);
        }
        assert_eq!(tx.request(64, 2, ()), LimitExceeded);
        assert_eq!(seq.observe(64, 2, "a"), LimitExceeded);
        assert_eq!(tx.reply(&0, 3, |_| true), Some(()));
        assert_eq!(seq.observe(0, 3, "b"), Complete);
        assert_eq!(tx.request(64, 4, ()), Pending);
        assert_eq!(seq.observe(64, 4, "a"), Pending);
    }
}
