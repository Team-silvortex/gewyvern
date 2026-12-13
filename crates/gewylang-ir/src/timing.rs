//! Event-time analysis. Only the host advances the observation horizon.
mod assertions;
pub use assertions::{AssertionReport, AssertionVerdict, BudgetResult, ExpectedPath};
mod chains;
mod policy;
pub use policy::{ChainPolicyReport, ChainTimeout, ChainWait};
mod replies;
use crate::{DefaultEventTime, EventTime};
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
pub(crate) use chains::ChainEnd;
pub use chains::{ChainTerminal, ChainTiming};
use core::time::Duration;
pub use replies::{FollowReport, ReplyTerminal, ReplyTiming, ReplyWait};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowProfile {
    pub id: String,
    pub duration_ms: u64,
    pub lateness_ms: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventWindow<T = DefaultEventTime> {
    pub start: T,
    pub end: T,
    pub cutoff: T,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutsideWindow {
    BeforeStart,
    AfterCutoff,
}

impl WindowProfile {
    pub fn accepts_timeout(&self, ms: u64) -> bool {
        ms > 0 && ms <= self.duration_ms && ms <= i64::MAX as u64
    }

    pub fn at<T: EventTime>(&self, end: T) -> EventWindow<T> {
        EventWindow {
            start: end
                .checked_earlier(Duration::from_millis(self.duration_ms))
                .unwrap_or(T::ORIGIN),
            end,
            cutoff: end
                .checked_later(Duration::from_millis(self.lateness_ms))
                .unwrap_or(end),
        }
    }
}

impl<T: EventTime> EventWindow<T> {
    pub fn outside(self, at: T) -> Option<OutsideWindow> {
        if at < self.start {
            Some(OutsideWindow::BeforeStart)
        } else if at > self.cutoff {
            Some(OutsideWindow::AfterCutoff)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Distribution {
    pub samples: usize,
    pub min_ns: u64,
    pub p50_ns: u64,
    pub p95_ns: u64,
    pub p99_ns: u64,
    pub max_ns: u64,
}

impl Distribution {
    pub(crate) fn from_samples(values: &mut [u64]) -> Option<Self> {
        if values.is_empty() {
            return None;
        }
        values.sort_unstable();
        let rank = |p: usize| values[(values.len() * p).div_ceil(100) - 1];
        Some(Self {
            samples: values.len(),
            min_ns: values[0],
            p50_ns: rank(50),
            p95_ns: rank(95),
            p99_ns: rank(99),
            max_ns: values[values.len() - 1],
        })
    }

    pub(crate) fn valid(&self, count: usize) -> bool {
        self.samples == count
            && count > 0
            && self.min_ns <= self.p50_ns
            && self.p50_ns <= self.p95_ns
            && self.p95_ns <= self.p99_ns
            && self.p99_ns <= self.max_ns
            && self.max_ns <= i64::MAX as u64
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct PhaseDuration {
    pub from: String,
    pub to: String,
    pub elapsed: Option<Distribution>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct TimingReport {
    pub timeout_ms: u64,
    pub frozen: bool,
    pub completed: usize,
    pub late: usize,
    pub pending: usize,
    pub timed_out: usize,
    pub ambiguous: usize,
    pub coalesced: usize,
    pub invalid_clock: usize,
    pub truncated: bool,
    pub total: Option<Distribution>,
    pub transitions: Vec<PhaseDuration>,
    #[cfg_attr(
        feature = "std",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub branches: Option<crate::BranchTiming>,
    #[cfg_attr(
        feature = "std",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub replies: Option<ReplyTiming>,
}

impl TimingReport {
    pub fn fits_window(&self, duration_ms: u64) -> bool {
        self.timeout_ms <= duration_ms
            && self
                .replies
                .as_ref()
                .and_then(|r| r.follow.as_ref())
                .and_then(|f| f.chains.as_ref())
                .is_none_or(|c| {
                    c.policy
                        .as_ref()
                        .and_then(|p| p.timeout_ms)
                        .is_none_or(|limit| limit <= duration_ms)
                        && c.assertions
                            .as_ref()
                            .is_none_or(|a| a.fits_window(duration_ms))
                })
    }

    pub(crate) fn empty(timeout_ms: u64, frozen: bool) -> Option<Self> {
        if timeout_ms == 0 || timeout_ms > i64::MAX as u64 {
            return None;
        }
        Some(Self {
            timeout_ms,
            frozen,
            completed: 0,
            late: 0,
            pending: 0,
            timed_out: 0,
            ambiguous: 0,
            coalesced: 0,
            invalid_clock: 0,
            truncated: false,
            total: None,
            transitions: Vec::new(),
            branches: None,
            replies: None,
        })
    }

    pub fn valid(&self) -> bool {
        if self.timeout_ms == 0
            || self.timeout_ms > i64::MAX as u64
            || self.late > self.completed
            || (!self.frozen && self.timed_out > 0)
        {
            return false;
        }
        if let Some(replies) = &self.replies {
            return self.branches.is_none() && replies.valid(self);
        }
        if let Some(branches) = &self.branches {
            return branches.valid(self);
        }
        let distribution = |value: &Option<Distribution>| match value {
            Some(d) => !self.truncated && d.valid(self.completed),
            None => self.truncated || self.completed == 0,
        };
        (1..gewylang_contract::Completion::MAX_PHASES).contains(&self.transitions.len())
            && (self.truncated || self.completed <= SAMPLE_BUDGET / (self.transitions.len() + 1))
            && distribution(&self.total)
            && self.transitions.iter().all(|t| {
                !t.from.is_empty() && !t.to.is_empty() && t.from != t.to && distribution(&t.elapsed)
            })
            && self.transitions.windows(2).all(|p| p[0].to == p[1].from)
    }
}

// Bound raw values across all transitions, not per flow or per metric.
pub(crate) const SAMPLE_BUDGET: usize = 65_536;

pub(crate) fn expired<T: EventTime>(end: Option<T>, start: T, timeout: Duration) -> bool {
    end.is_some_and(|end| end.saturating_elapsed(start) > timeout)
}

pub struct TimingCollector<T = DefaultEventTime> {
    end: Option<T>,
    timeout: Duration,
    report: TimingReport,
    samples: Vec<Vec<u64>>,
    chain_samples: Option<alloc::boxed::Box<chains::ChainSamples>>,
}

impl TimingCollector {
    /// Keep an untyped `None` horizon usable with the default host clock.
    pub fn new(
        timeout_ms: u64,
        end: Option<DefaultEventTime>,
        phases: &[impl AsRef<str>],
    ) -> Option<Self> {
        Self::with_event_time(timeout_ms, end, phases)
    }
}

impl<T: EventTime> TimingCollector<T> {
    pub(crate) fn horizon(&self) -> Option<T> {
        self.end
    }

    pub fn with_event_time(
        timeout_ms: u64,
        end: Option<T>,
        phases: &[impl AsRef<str>],
    ) -> Option<Self> {
        if !(2..=gewylang_contract::Completion::MAX_PHASES).contains(&phases.len()) {
            return None;
        }
        let transitions = phases
            .windows(2)
            .map(|pair| PhaseDuration {
                from: pair[0].as_ref().to_owned(),
                to: pair[1].as_ref().to_owned(),
                elapsed: None,
            })
            .collect();
        Some(Self {
            end,
            timeout: Duration::from_millis(timeout_ms),
            report: TimingReport {
                transitions,
                ..TimingReport::empty(timeout_ms, end.is_some())?
            },
            samples: vec![Vec::new(); phases.len()],
            chain_samples: None,
        })
    }

    /// Match the same greedy subsequence as ordered_phases, then start
    /// a fresh path. Missing timestamps never change the evidence verdict.
    pub fn ordered<'a>(
        &mut self,
        phases: &[String],
        stages: impl Iterator<Item = (&'a str, Option<T>)>,
    ) -> bool {
        if phases.len() < 2 {
            return false;
        }
        let mut path = Vec::with_capacity(phases.len());
        let mut next = 0;
        let mut found = false;
        for (name, time) in stages {
            if name != phases[next] {
                continue;
            }
            next += 1;
            if let Some(at) = time {
                path.push(at);
            }
            if next == phases.len() {
                found = true;
                self.complete(&path);
                path.clear();
                next = 0;
            }
        }
        if next != path.len() || !path.is_sorted() {
            self.invalid_clock();
        } else if let Some(start) = path.first() {
            self.unanswered(*start);
        }
        found
    }

    pub fn complete(&mut self, times: &[T]) {
        if self.report.replies.is_some() || times.len() != self.samples.len() || !times.is_sorted()
        {
            self.report.invalid_clock += 1;
            return;
        }
        let total = times[times.len() - 1].saturating_elapsed(times[0]);
        if total.as_nanos() > i64::MAX as u128 {
            self.report.invalid_clock += 1;
            return;
        }
        self.report.completed += 1;
        self.report.late += usize::from(total > self.timeout);
        if self.report.truncated || self.report.completed > SAMPLE_BUDGET / times.len() {
            self.truncate();
            return;
        }
        self.samples[0].push(total.as_nanos() as u64);
        for (values, pair) in self.samples[1..].iter_mut().zip(times.windows(2)) {
            values.push(pair[1].saturating_elapsed(pair[0]).as_nanos() as u64);
        }
    }

    pub fn unanswered(&mut self, start: T) {
        // Equality still admits an on-time reply. Lateness is an admission
        // allowance, never evidence that the clock advanced to the cutoff.
        if expired(self.end, start, self.timeout) {
            self.report.timed_out += 1;
        } else {
            self.report.pending += 1;
        }
    }

    pub(crate) fn invalid_clock(&mut self) {
        self.report.invalid_clock += 1;
    }

    pub fn ambiguous(&mut self) {
        self.report.ambiguous += 1;
    }

    pub fn coalesced(&mut self) {
        self.report.coalesced += 1;
    }

    pub fn truncate(&mut self) {
        self.report.truncated = true;
        if let Some(follow) = self.follow_report() {
            follow.truncated = true;
        }
    }

    pub fn finish(mut self) -> TimingReport {
        if !self.report.truncated {
            if let Some(replies) = &mut self.report.replies {
                for (terminal, samples) in replies.terminals.iter_mut().zip(&mut self.samples) {
                    terminal.total = Distribution::from_samples(samples);
                }
                if let (Some(follow), Some(raw)) = (&mut replies.follow, self.chain_samples)
                    && !follow.truncated
                {
                    raw.finish(follow);
                }
            } else {
                self.report.total = Distribution::from_samples(&mut self.samples[0]);
                for (edge, values) in self
                    .report
                    .transitions
                    .iter_mut()
                    .zip(&mut self.samples[1..])
                {
                    edge.elapsed = Distribution::from_samples(values);
                }
            }
        }
        if let Some(verdict) = self.report.assertion_verdict()
            && let Some(checks) = self
                .report
                .replies
                .as_mut()
                .and_then(|r| r.follow.as_mut())
                .and_then(|f| f.chains.as_mut())
                .and_then(|c| c.assertions.as_mut())
        {
            checks.verdict = verdict;
        }
        self.report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyedSequence, Transactions};
    use gewylang_contract::RetryPolicy;

    fn ms(n: u64) -> DefaultEventTime {
        DefaultEventTime::ORIGIN + Duration::from_millis(n)
    }

    #[test]
    fn retained_edges_are_inclusive_and_cutoff_is_not_a_deadline_clock() {
        let window = WindowProfile {
            id: "x".into(),
            duration_ms: 100,
            lateness_ms: 20,
        }
        .at(ms(500));
        assert_eq!(window.outside(ms(399)), Some(OutsideWindow::BeforeStart));
        assert_eq!(window.outside(ms(400)), None);
        assert_eq!(window.outside(ms(520)), None);
        assert_eq!(window.outside(ms(521)), Some(OutsideWindow::AfterCutoff));
        let mut timer = TimingCollector::new(10, Some(window.end), &["a", "b"]).unwrap();
        for n in [489, 490, 501] {
            timer.unanswered(ms(n));
        }
        let r = timer.finish();
        assert!(r.valid());
        assert_eq!((r.timed_out, r.pending, r.total), (1, 2, None));
    }

    #[test]
    fn exact_ranks_use_whole_paths_not_sums_of_percentiles() {
        let mut timer = TimingCollector::new(80, None, &["a", "b", "c"]).unwrap();
        for n in 1..=100 {
            timer.complete(&[ms(0), ms(n), ms(100)]);
        }
        let r = timer.finish();
        assert!(r.valid());
        assert_eq!((r.completed, r.late), (100, 100));
        let a = r.transitions[0].elapsed.as_ref().unwrap();
        assert_eq!(
            (a.p50_ns, a.p95_ns, a.p99_ns),
            (50_000_000, 95_000_000, 99_000_000)
        );
        assert_eq!(
            r.transitions[1].elapsed.as_ref().unwrap().p95_ns,
            94_000_000
        );
        assert_eq!(r.total.unwrap().p95_ns, 100_000_000);
    }

    #[test]
    fn reversed_clock_is_neither_zero_nor_timeout_and_keys_are_independent() {
        let mut timer = TimingCollector::new(50, Some(ms(200)), &["a", "b"]).unwrap();
        let mut tx = Transactions::new(RetryPolicy::Coalesce);
        let mut seq = KeyedSequence::timed(&["a", "b"]);
        for key in 1..=2 {
            assert_eq!(tx.request(key, ms(30), ()), crate::Progress::Pending);
            assert!(!tx.reply_timed(&key, ms(20), &mut timer));
            seq.observe_timed(key, ms(30), "a", &mut timer);
            seq.observe_timed(key, ms(20), "b", &mut timer);
        }
        assert!(tx.reply_timed(&2, ms(80), &mut timer));
        seq.observe_timed(2, ms(80), "b", &mut timer);
        tx.finish_timing(&mut timer);
        seq.finish_timing(&mut timer);
        let r = timer.finish();
        assert!(r.valid());
        assert_eq!(
            (r.invalid_clock, r.completed, r.late, r.timed_out),
            (2, 2, 0, 0)
        );
        assert_eq!(r.total.unwrap().min_ns, 50_000_000);
    }

    #[test]
    fn raw_duration_budget_does_not_publish_prefix_percentiles() {
        let mut timer = TimingCollector::new(10, None, &["a", "b"]).unwrap();
        for _ in 0..SAMPLE_BUDGET / 2 {
            timer.complete(&[ms(1), ms(2)]);
        }
        timer.complete(&[ms(1), ms(50)]);
        let r = timer.finish();
        assert!(r.truncated && r.valid());
        assert_eq!((r.completed, r.late), (SAMPLE_BUDGET / 2 + 1, 1));
        assert!(r.total.is_none() && r.transitions[0].elapsed.is_none());
    }
}
