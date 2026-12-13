//! Timing follows the exact evidence cursor; never re-match a path by name.
use super::{BranchMatcher, BranchOutcome, Stop};
use crate::timing::{SAMPLE_BUDGET, expired};
use crate::{DefaultEventTime, EventTime};
use crate::{Distribution, PhaseDuration, TimingReport};
use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;
use gewylang_contract::{BranchPlan, Completion};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct BranchTiming {
    pub terminals: BTreeMap<String, TerminalTiming>,
    /// Keys rejected for a premature exit, wrong loop order or excess round.
    #[cfg_attr(feature = "std", serde(default, skip_serializing_if = "is_zero"))]
    pub repeat_rejected: usize,
    #[cfg_attr(feature = "std", serde(default, skip_serializing_if = "is_zero"))]
    pub field_missing: usize,
    #[cfg_attr(feature = "std", serde(default, skip_serializing_if = "is_zero"))]
    pub comparison_missed: usize,
    /// Last phase at the deadline (or at observation for pending paths).
    pub waits: BTreeMap<String, BranchWait>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct TerminalTiming {
    pub observed: usize,
    pub completed: usize,
    pub untimed: usize,
    pub invalid_clock: usize,
    pub late: usize,
    pub pending: usize,
    pub timed_out: usize,
    pub total: Option<Distribution>,
    pub transitions: Vec<PhaseDuration>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct BranchWait {
    pub candidates: Vec<String>,
    pub pending: usize,
    pub timed_out: usize,
}

#[cfg(feature = "std")]
fn is_zero(value: &usize) -> bool {
    *value == 0
}

#[derive(Default)]
struct Samples {
    totals: Vec<u64>,
    edges: BTreeMap<(String, String), Vec<u64>>,
}

pub struct BranchTimingCollector<'a, C = DefaultEventTime> {
    plan: &'a BranchPlan,
    end: Option<C>,
    timeout: Duration,
    report: TimingReport,
    branches: BranchTiming,
    samples: BTreeMap<String, Samples>,
    remaining: usize,
}

impl<'a> BranchTimingCollector<'a> {
    pub fn new(
        plan: &'a BranchPlan,
        timeout_ms: u64,
        end: Option<DefaultEventTime>,
    ) -> Option<Self> {
        Self::with_event_time(plan, timeout_ms, end)
    }
}

impl<'a, C: EventTime> BranchTimingCollector<'a, C> {
    pub fn with_event_time(plan: &'a BranchPlan, timeout_ms: u64, end: Option<C>) -> Option<Self> {
        let mut branches = BranchTiming::default();
        for (name, _) in plan.cases() {
            branches
                .terminals
                .insert(name.into(), TerminalTiming::default());
        }
        Some(Self {
            plan,
            end,
            timeout: Duration::from_millis(timeout_ms),
            report: TimingReport::empty(timeout_ms, end.is_some())?,
            branches,
            samples: BTreeMap::new(),
            remaining: SAMPLE_BUDGET,
        })
    }

    fn complete(&mut self, name: &str, path: Option<Vec<(&str, C)>>) {
        let Some(terminal) = self.branches.terminals.get_mut(name) else {
            self.report.truncated = true;
            return;
        };
        terminal.observed += 1;
        if matches!(path.as_deref(), Some([_])) {
            terminal.untimed += 1;
            return;
        }
        let Some(path) = path else {
            terminal.invalid_clock += 1;
            self.report.invalid_clock += 1;
            return;
        };
        let elapsed = path[path.len() - 1].1.saturating_elapsed(path[0].1);
        terminal.completed += 1;
        self.report.completed += 1;
        if elapsed > self.timeout {
            terminal.late += 1;
            self.report.late += 1;
        }
        if self.report.truncated || path.len() > self.remaining {
            self.report.truncated = true;
            return;
        }
        self.remaining -= path.len();
        let samples = self.samples.entry(name.to_owned()).or_default();
        samples.totals.push(elapsed.as_nanos() as u64);
        for pair in path.windows(2) {
            let [(from, start), (to, end)] = pair else {
                continue;
            };
            let delta = end.saturating_elapsed(*start);
            samples
                .edges
                .entry(((*from).into(), (*to).into()))
                .or_default()
                .push(delta.as_nanos() as u64);
        }
    }

    fn wait(&mut self, path: &[(&str, C)]) {
        let (mut phase, start) = path[0];
        let overdue = expired(self.end, start, self.timeout);
        // A late intermediate observation cannot retroactively pick a branch
        // for a deadline that passed while its prefix was still shared.
        for &(name, at) in &path[1..] {
            if overdue && expired(Some(at), start, self.timeout) {
                break;
            }
            phase = name;
        }
        let wait = self
            .branches
            .waits
            .entry(phase.into())
            .or_insert_with(|| BranchWait {
                candidates: self
                    .plan
                    .cases()
                    .filter(|(_, path)| path.iter().any(|p| p == phase))
                    .map(|(name, _)| name.to_owned())
                    .collect(),
                ..BranchWait::default()
            });
        if overdue {
            wait.timed_out += 1;
            self.report.timed_out += 1;
        } else {
            wait.pending += 1;
            self.report.pending += 1;
        }
        // A shared prefix is one wait, not a failure of every possible leaf.
        if let [name] = wait.candidates.as_slice()
            && let Some(terminal) = self.branches.terminals.get_mut(name)
        {
            if overdue {
                terminal.timed_out += 1;
            } else {
                terminal.pending += 1;
            }
        }
    }

    pub fn truncate(&mut self) {
        self.report.truncated = true;
    }

    pub fn finish(mut self) -> TimingReport {
        if !self.report.truncated {
            for (name, mut samples) in self.samples {
                if let Some(terminal) = self.branches.terminals.get_mut(&name) {
                    terminal.total = Distribution::from_samples(&mut samples.totals);
                    terminal.transitions = samples
                        .edges
                        .into_iter()
                        .map(|((from, to), mut values)| PhaseDuration {
                            from,
                            to,
                            elapsed: Distribution::from_samples(&mut values),
                        })
                        .collect();
                }
            }
        }
        self.report.branches = Some(self.branches);
        self.report
    }
}

impl<K: Ord, T: Ord> BranchMatcher<'_, K, T> {
    /// Finalize a single-outcome flow.
    pub fn finish_timing<'s, C: EventTime>(
        self,
        timer: &mut BranchTimingCollector<'_, C>,
        outcome: Option<&BranchOutcome>,
        stage: impl Fn(usize) -> Option<(&'s str, C)>,
    ) {
        self.finish_timings(timer, outcome.map_or(&[], core::slice::from_ref), stage);
    }

    /// Partitioned branches retain independent waits after another key completes.
    pub fn finish_timings<'s, C: EventTime>(
        self,
        timer: &mut BranchTimingCollector<'_, C>,
        outcomes: &[BranchOutcome],
        stage: impl Fn(usize) -> Option<(&'s str, C)>,
    ) {
        let trace = |indices: &[usize]| {
            if !(1..=Completion::MAX_PHASES).contains(&indices.len()) {
                return None;
            }
            let path = indices
                .iter()
                .map(|&i| stage(i))
                .collect::<Option<Vec<_>>>()?;
            let elapsed = path.last()?.1.saturating_elapsed(path.first()?.1);
            (path.is_sorted_by_key(|(_, at)| *at) && elapsed.as_nanos() <= i64::MAX as u128)
                .then_some(path)
        };
        timer.branches.repeat_rejected += self.rejected.len();
        timer.branches.field_missing += self.missing;
        timer.branches.comparison_missed += self.mismatched;
        timer.report.ambiguous += self.ambiguous.len();
        if self.truncated() || outcomes.len() != self.completed {
            timer.truncate();
        }
        for outcome in outcomes {
            timer.complete(&outcome.terminal, trace(&outcome.stages));
        }
        match self.stop {
            Some(Stop::Ambiguous) => timer.report.ambiguous += 1,
            None => {
                for cursor in self.cursors.into_values() {
                    if !cursor.reversed
                        && let Some(path) = trace(&cursor.stages)
                    {
                        timer.wait(&path);
                    } else {
                        timer.report.invalid_clock += 1;
                    }
                }
            }
            Some(Stop::Complete | Stop::Truncated) => {}
        }
    }
}

impl BranchTiming {
    pub(crate) fn valid(&self, report: &TimingReport) -> bool {
        self.checked(report).is_some()
    }

    // These values also arrive via JSON replay, so even totals must use checked arithmetic.
    fn checked(&self, report: &TimingReport) -> Option<()> {
        if !(1..=BranchPlan::MAX_TERMINALS).contains(&self.terminals.len())
            || self.waits.len() > Completion::MAX_PHASES
            || report.total.is_some()
            || !report.transitions.is_empty()
            || report.coalesced != 0
        {
            return None;
        }
        let mut unique = BTreeMap::<&str, (usize, usize)>::new();
        let (mut pending, mut timed_out) = (0usize, 0usize);
        for (phase, wait) in &self.waits {
            if !BranchPlan::valid_name(phase)
                || wait.candidates.is_empty()
                || wait.candidates.len() > self.terminals.len()
                || wait.candidates.windows(2).any(|p| p[0] >= p[1])
                || wait
                    .candidates
                    .iter()
                    .any(|name| !self.terminals.contains_key(name))
                || wait.pending.checked_add(wait.timed_out)? == 0
            {
                return None;
            }
            pending = pending.checked_add(wait.pending)?;
            timed_out = timed_out.checked_add(wait.timed_out)?;
            if let [name] = wait.candidates.as_slice() {
                let (p, t) = unique.entry(name).or_default();
                *p = p.checked_add(wait.pending)?;
                *t = t.checked_add(wait.timed_out)?;
            }
        }
        let (mut completed, mut late, mut invalid) = (0usize, 0usize, 0usize);
        let mut remaining = SAMPLE_BUDGET;
        for (name, terminal) in &self.terminals {
            if !BranchPlan::valid_name(name)
                || terminal.late > terminal.completed
                || terminal
                    .completed
                    .checked_add(terminal.untimed)?
                    .checked_add(terminal.invalid_clock)?
                    != terminal.observed
                || unique.get(name.as_str()).copied().unwrap_or_default()
                    != (terminal.pending, terminal.timed_out)
            {
                return None;
            }
            completed = completed.checked_add(terminal.completed)?;
            late = late.checked_add(terminal.late)?;
            invalid = invalid.checked_add(terminal.invalid_clock)?;
            if report.truncated || terminal.completed == 0 {
                if terminal.total.is_some() || !terminal.transitions.is_empty() {
                    return None;
                }
                continue;
            }
            let total = terminal.total.as_ref()?;
            let deadline_ns = u128::from(report.timeout_ms) * 1_000_000;
            if !total.valid(terminal.completed)
                || (u128::from(total.min_ns) > deadline_ns) != (terminal.late == terminal.completed)
                || (u128::from(total.max_ns) > deadline_ns) != (terminal.late > 0)
            {
                return None;
            }
            remaining = remaining.checked_sub(total.samples)?;
            let mut previous = None;
            let mut edges = 0usize;
            for edge in &terminal.transitions {
                let key = (&edge.from, &edge.to);
                let d = edge.elapsed.as_ref()?;
                if !BranchPlan::valid_name(&edge.from)
                    || !BranchPlan::valid_name(&edge.to)
                    || previous.is_some_and(|last| last >= key)
                    || !d.valid(d.samples)
                    || d.max_ns > total.max_ns
                {
                    return None;
                }
                remaining = remaining.checked_sub(d.samples)?;
                edges += d.samples;
                previous = Some(key);
            }
            if edges < terminal.completed
                || edges > terminal.completed * (Completion::MAX_PHASES - 1)
            {
                return None;
            }
        }
        ((pending, timed_out, completed, late)
            == (
                report.pending,
                report.timed_out,
                report.completed,
                report.late,
            )
            && invalid <= report.invalid_clock)
            .then_some(())
    }

    /// An edge can appear several times per outcome, but never more often
    /// than recorded. Clock-invalid paths may have contributed no samples.
    pub fn matches_outcomes<'a, P: Iterator<Item = &'a str>>(
        &self,
        outcomes: impl Iterator<Item = (&'a BranchOutcome, P)>,
        truncated: bool,
    ) -> bool {
        let mut counts = BTreeMap::<&str, (usize, usize)>::new();
        let mut samples = BTreeMap::new();
        for (name, terminal) in &self.terminals {
            for edge in &terminal.transitions {
                let Some(d) = &edge.elapsed else { return false };
                samples.insert(
                    (name.as_str(), edge.from.as_str(), edge.to.as_str()),
                    d.samples,
                );
            }
        }
        for (outcome, phases) in outcomes {
            let name = outcome.terminal.as_str();
            let Some(terminal) = self.terminals.get(name) else {
                return false;
            };
            let (observed, untimed) = counts.entry(name).or_default();
            *observed += 1;
            *untimed += usize::from(outcome.stages.len() == 1);
            let mut prior = None;
            for phase in phases {
                if let Some(from) = prior {
                    match samples.get_mut(&(name, from, phase)) {
                        Some(n) if *n > 0 => *n -= 1,
                        _ if truncated || terminal.invalid_clock > 0 => {}
                        _ => return false,
                    }
                }
                prior = Some(phase);
            }
        }
        samples.values().all(|&n| n == 0)
            && self.terminals.iter().all(|(name, t)| {
                counts.get(name.as_str()).copied().unwrap_or_default() == (t.observed, t.untimed)
            })
    }
}
