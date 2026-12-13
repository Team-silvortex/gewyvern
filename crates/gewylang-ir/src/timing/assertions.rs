//! Assertions describe confirmed whole paths. They never select or suppress a reply.
use super::{ChainTiming, FollowReport, ReplyTiming, TimingReport};
use alloc::{boxed::Box, string::String, vec::Vec};
use core::time::Duration;
use gewylang_contract::{ChainAssertions, TransactionPlan};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum AssertionVerdict {
    #[default]
    Unknown,
    Pass,
    Fail,
}

impl AssertionVerdict {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Pass => "pass",
            Self::Fail => "fail",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ExpectedPath {
    pub rounds: usize,
    pub terminal: String,
    pub matched: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct BudgetResult {
    pub limit_ms: u64,
    pub exceeded: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct AssertionReport {
    pub verdict: AssertionVerdict,
    pub passed: usize,
    pub failed: usize,
    pub allowed_terminals: Vec<String>,
    pub unexpected_terminal: usize,
    pub expected_paths: Vec<ExpectedPath>,
    pub unexpected_path: usize,
    pub total: Option<BudgetResult>,
    pub wait: Option<BudgetResult>,
    pub gap: Option<BudgetResult>,
}

impl TimingReport {
    pub(super) fn assertion_verdict(&self) -> Option<AssertionVerdict> {
        let replies = self.replies.as_ref()?;
        let f = replies.follow.as_ref()?;
        let c = f.chains.as_ref()?;
        if c.assertions.as_ref()?.failed != 0 {
            return Some(AssertionVerdict::Fail);
        }
        // An unanswered first offer has no confirmed edge, hence no 'open' row.
        let source = replies
            .terminals
            .iter()
            .find(|r| r.request == f.request && r.reply == f.reply)?;
        let incomplete = c.completed == 0
            || c.open != 0
            || c.partial != 0
            || source.observed != f.linked
            || f.ambiguous != 0
            || f.truncated
            || self.truncated
            || self.ambiguous != 0
            || self.invalid_clock != 0
            || self.coalesced != 0;
        Some(if incomplete {
            AssertionVerdict::Unknown
        } else {
            AssertionVerdict::Pass
        })
    }
}

impl AssertionReport {
    pub(super) fn new(rule: &ChainAssertions) -> Box<Self> {
        let limits = rule.latency.unwrap_or_default();
        let budget = |limit_ms| BudgetResult {
            limit_ms,
            exceeded: 0,
        };
        Box::new(Self {
            allowed_terminals: rule.terminals.clone(),
            expected_paths: rule
                .paths
                .iter()
                .map(|(rounds, name)| ExpectedPath {
                    rounds: *rounds,
                    terminal: name.clone(),
                    matched: 0,
                })
                .collect(),
            total: limits.total_ms.map(budget),
            wait: limits.wait_ms.map(budget),
            gap: limits.gap_ms.map(budget),
            ..Default::default()
        })
    }

    fn allowed(&self, reply: &str) -> bool {
        self.allowed_terminals.is_empty() || self.allowed_terminals.iter().any(|name| name == reply)
    }

    pub(super) fn observe(
        &mut self,
        reply: &str,
        rounds: usize,
        total: Duration,
        wait: Duration,
        gap: Duration,
    ) {
        let mut failed = !self.allowed(reply);
        self.unexpected_terminal += usize::from(failed);
        if !self.expected_paths.is_empty() {
            if let Some(path) = self
                .expected_paths
                .iter_mut()
                .find(|p| p.rounds == rounds && p.terminal == reply)
            {
                path.matched += 1;
            } else {
                failed = true;
                self.unexpected_path += 1;
            }
        }
        for (budget, value) in [
            (&mut self.total, total),
            (&mut self.wait, wait),
            (&mut self.gap, gap),
        ] {
            if let Some(b) = budget
                && value > Duration::from_millis(b.limit_ms)
            {
                b.exceeded += 1;
                failed = true;
            }
        }
        self.failed += usize::from(failed);
        self.passed += usize::from(!failed);
    }

    fn budgets(&self) -> impl Iterator<Item = &BudgetResult> {
        [&self.total, &self.wait, &self.gap].into_iter().flatten()
    }

    pub(super) fn fits_window(&self, duration_ms: u64) -> bool {
        self.budgets().all(|b| b.limit_ms <= duration_ms)
    }

    pub(super) fn checked(
        &self,
        report: &TimingReport,
        replies: &ReplyTiming,
        f: &FollowReport,
        c: &ChainTiming,
    ) -> Option<()> {
        let eligible = |name: &str| {
            (f.request != f.next_request || name != f.reply)
                && replies
                    .terminals
                    .iter()
                    .any(|t| t.request == f.next_request && t.reply == name)
        };
        if self.verdict != report.assertion_verdict()?
            || self.passed.checked_add(self.failed)? != c.completed
            || self.allowed_terminals.len() > TransactionPlan::MAX_REPLY_RULES
            || self.expected_paths.len() > TransactionPlan::MAX_REPLY_RULES
            || self.allowed_terminals.iter().any(|n| !eligible(n))
            || self.allowed_terminals.windows(2).any(|w| w[0] >= w[1])
            || (self.allowed_terminals.is_empty()
                && self.expected_paths.is_empty()
                && self.budgets().next().is_none())
        {
            return None;
        }
        let denied = c
            .terminals
            .iter()
            .filter(|(n, _)| !self.allowed(n))
            .try_fold(0usize, |sum, (_, t)| sum.checked_add(t.observed))?;
        if denied != self.unexpected_terminal
            || denied > self.failed
            || self.unexpected_path > self.failed
        {
            return None;
        }
        let mut causes = denied;
        if self.expected_paths.is_empty() {
            if self.unexpected_path != 0 {
                return None;
            }
        } else {
            // Disallowed terminals are necessarily outside every expected path.
            causes = self.unexpected_path;
            if denied > causes {
                return None;
            }
            self.check_paths(f, c, eligible)?;
        }
        for b in self.budgets() {
            if !(1..=i64::MAX as u64).contains(&b.limit_ms) || b.exceeded > self.failed {
                return None;
            }
            causes = causes.checked_add(b.exceeded)?;
        }
        if !f.truncated {
            if let Some(b) = &self.total {
                c.check_exceeded(b.limit_ms, b.exceeded, |t| t.total.as_ref())?;
            }
            if let Some(b) = &self.wait {
                c.check_exceeded(b.limit_ms, b.exceeded, |t| t.wait_total.as_ref())?;
            }
            if let (Some(b), Some(gaps)) = (&self.gap, &c.wait) {
                let limit = u128::from(b.limit_ms) * 1_000_000;
                if (u128::from(gaps.min_ns) > limit && b.exceeded != c.completed)
                    || (u128::from(gaps.max_ns) <= limit && b.exceeded != 0)
                    || (c.open == 0
                        && c.partial == 0
                        && u128::from(gaps.max_ns) > limit
                        && b.exceeded == 0)
                {
                    return None;
                }
            }
        }
        (self.failed <= causes).then_some(())
    }

    fn check_paths(
        &self,
        f: &FollowReport,
        c: &ChainTiming,
        eligible: impl Fn(&str) -> bool,
    ) -> Option<()> {
        let mut count = self.unexpected_path;
        let mut edges = self
            .unexpected_path
            .checked_add(c.open)?
            .checked_add(c.partial)?;
        let mut last = None;
        for path in &self.expected_paths {
            let key = (path.rounds, &path.terminal);
            if last.is_some_and(|prev| prev >= key)
                || !eligible(&path.terminal)
                || !self.allowed(&path.terminal)
                || !(2..=crate::matching::MAX_KEYS + 1).contains(&path.rounds)
                || (f.request != f.next_request && path.rounds > 2)
                || (path.matched != 0 && path.rounds > f.max_rounds)
            {
                return None;
            }
            last = Some(key);
            count = count.checked_add(path.matched)?;
            edges = edges.checked_add((path.rounds - 1).checked_mul(path.matched)?)?;
            let same = self
                .expected_paths
                .iter()
                .filter(|p| p.terminal == path.terminal)
                .try_fold(0usize, |n, p| n.checked_add(p.matched))?;
            if same > c.terminals.get(&path.terminal).map_or(0, |t| t.observed) {
                return None;
            }
        }
        let all_matched = self.unexpected_path == 0 && c.open == 0 && c.partial == 0;
        (count == c.completed && edges <= f.linked && (!all_matched || edges == f.linked))
            .then_some(())
    }
}
