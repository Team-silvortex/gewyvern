//! Edge gaps and whole-chain durations have different sample populations.
use super::{Distribution, EventTime, FollowReport, SAMPLE_BUDGET, TimingCollector};
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ChainTiming {
    pub completed: usize,
    pub open: usize,
    pub partial: usize,
    pub wait: Option<Distribution>,
    pub terminals: BTreeMap<String, ChainTerminal>,
    #[cfg_attr(
        feature = "std",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub policy: Option<alloc::boxed::Box<super::ChainPolicyReport>>,
    #[cfg_attr(
        feature = "std",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub assertions: Option<alloc::boxed::Box<super::AssertionReport>>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ChainTerminal {
    pub observed: usize,
    pub total: Option<Distribution>,
    pub wait_total: Option<Distribution>,
}

pub(crate) enum ChainEnd {
    Continues,
    Open,
    Partial,
    Terminal {
        total: Duration,
        wait_total: Duration,
        max_gap: Duration,
    },
}

#[derive(Default)]
pub(super) struct ChainSamples {
    used: usize,
    wait: Vec<u64>,
    terminals: BTreeMap<String, (Vec<u64>, Vec<u64>)>,
}

impl ChainSamples {
    pub(super) fn reserve(
        &mut self,
        report: &mut FollowReport,
        budget: usize,
        count: usize,
    ) -> bool {
        if report.truncated || self.used + count > budget {
            report.truncated = true;
            if self.used > 0 {
                *self = Self::default();
            }
            return false;
        }
        self.used += count;
        true
    }

    pub(super) fn finish(mut self, report: &mut FollowReport) {
        let Some(chains) = &mut report.chains else {
            return;
        };
        chains.wait = Distribution::from_samples(&mut self.wait);
        for (name, (mut totals, mut waits)) in self.terminals {
            if let Some(row) = chains.terminals.get_mut(&name) {
                row.total = Distribution::from_samples(&mut totals);
                row.wait_total = Distribution::from_samples(&mut waits);
            }
        }
    }
}

impl<T: EventTime> TimingCollector<T> {
    pub(crate) fn record_link(&mut self, reply: &str, depth: usize, gap: Duration, end: ChainEnd) {
        let Some(replies) = &mut self.report.replies else {
            return;
        };
        let (Some(follow), Some(raw)) = (&mut replies.follow, &mut self.chain_samples) else {
            return;
        };
        let Some(chains) = &mut follow.chains else {
            return;
        };
        follow.linked += 1;
        follow.max_rounds = follow.max_rounds.max(depth);
        *follow.outcomes.entry(reply.into()).or_default() += 1;
        let metrics = match end {
            ChainEnd::Terminal {
                total,
                wait_total,
                max_gap,
            } => {
                chains.completed += 1;
                chains.terminals.entry(reply.into()).or_default().observed += 1;
                if let Some(checks) = &mut chains.assertions {
                    checks.observe(reply, depth, total, wait_total, max_gap);
                }
                Some((total.as_nanos(), wait_total.as_nanos()))
            }
            other => {
                chains.open += usize::from(matches!(other, ChainEnd::Open));
                chains.partial += usize::from(matches!(other, ChainEnd::Partial));
                None
            }
        };
        let gap = gap.as_nanos();
        if gap > i64::MAX as u128
            || metrics.is_some_and(|(total, wait)| total > i64::MAX as u128 || wait > total)
        {
            follow.truncated = true;
        }
        let budget = SAMPLE_BUDGET.saturating_sub(self.report.completed + replies.consumed);
        if !raw.reserve(follow, budget, if metrics.is_some() { 3 } else { 1 }) {
            return;
        }
        raw.wait.push(gap as u64);
        if let Some((total, wait)) = metrics {
            let (totals, waits) = raw.terminals.entry(reply.into()).or_default();
            totals.push(total as u64);
            waits.push(wait as u64);
        }
    }
}

impl ChainTiming {
    // Extrema constrain how many individual observations can exceed a limit.
    pub(super) fn check_exceeded(
        &self,
        limit_ms: u64,
        exceeded: usize,
        metric: fn(&ChainTerminal) -> Option<&Distribution>,
    ) -> Option<()> {
        let deadline = u128::from(limit_ms) * 1_000_000;
        let (mut min, mut max) = (0usize, 0usize);
        for terminal in self.terminals.values() {
            let d = metric(terminal)?;
            if u128::from(d.min_ns) > deadline {
                min = min.checked_add(d.samples)?;
                max = max.checked_add(d.samples)?;
            } else if u128::from(d.max_ns) > deadline {
                min = min.checked_add(1)?;
                max = max.checked_add(d.samples.checked_sub(1)?)?;
            }
        }
        (min..=max).contains(&exceeded).then_some(())
    }

    pub(super) fn checked(&self, follow: &FollowReport, budget: usize) -> Option<()> {
        let paths = self
            .completed
            .checked_add(self.open)?
            .checked_add(self.partial)?;
        if paths > follow.linked || (paths == 0) != (follow.linked == 0) {
            return None;
        }
        if paths > 0 {
            let longest = follow.max_rounds.checked_sub(1)?;
            if longest > follow.linked - paths + 1 || paths.checked_mul(longest)? < follow.linked {
                return None;
            }
        }
        let intermediate = if follow.request == follow.next_request {
            follow.outcomes.get(&follow.reply).copied().unwrap_or(0)
        } else {
            0
        };
        let final_edges = follow.linked.checked_sub(intermediate)?;
        if self.completed > final_edges || final_edges > self.completed.checked_add(self.partial)? {
            return None;
        }
        if follow.truncated || follow.linked == 0 {
            if self.wait.is_some() {
                return None;
            }
        } else if !self.wait.as_ref()?.valid(follow.linked)
            || follow.linked.checked_add(self.completed.checked_mul(2)?)? > budget
        {
            return None;
        }
        let mut count = 0usize;
        for (name, terminal) in &self.terminals {
            if terminal.observed == 0
                || terminal.observed > *follow.outcomes.get(name)?
                || (follow.request == follow.next_request && name == &follow.reply)
            {
                return None;
            }
            count = count.checked_add(terminal.observed)?;
            if follow.truncated {
                if terminal.total.is_some() || terminal.wait_total.is_some() {
                    return None;
                }
                continue;
            }
            let total = terminal.total.as_ref()?;
            let wait = terminal.wait_total.as_ref()?;
            if !total.valid(terminal.observed)
                || !wait.valid(terminal.observed)
                || wait.min_ns < self.wait.as_ref()?.min_ns
                || wait.min_ns > total.min_ns
                || wait.max_ns > total.max_ns
                || wait.p50_ns > total.p50_ns
                || wait.p95_ns > total.p95_ns
                || wait.p99_ns > total.p99_ns
            {
                return None;
            }
        }
        (count == self.completed).then_some(())
    }
}
