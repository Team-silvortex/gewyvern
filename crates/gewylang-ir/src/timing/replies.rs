//! Each compatible request/reply pair has a separate sample population.
use super::{Distribution, EventTime, SAMPLE_BUDGET, TimingCollector, TimingReport, expired};
use alloc::{collections::BTreeMap, string::String, vec, vec::Vec};
use core::time::Duration;
use gewylang_contract::{
    FollowRule, ReplyAction, ReplyRule, TransactionPlan, valid_component_name,
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ReplyTiming {
    pub terminals: Vec<ReplyTerminal>,
    pub consumed: usize,
    pub consumed_late: usize,
    pub waits: BTreeMap<String, ReplyWait>,
    #[cfg_attr(
        feature = "std",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub follow: Option<FollowReport>,
}

/// Counts confirmed edges, not authentication results or distinct sessions.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct FollowReport {
    pub request: String,
    pub reply: String,
    pub next_request: String,
    pub field: String,
    pub linked: usize,
    pub max_rounds: usize,
    pub ambiguous: usize,
    pub truncated: bool,
    pub outcomes: BTreeMap<String, usize>,
    #[cfg_attr(
        feature = "std",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub chains: Option<super::ChainTiming>,
}

impl FollowReport {
    fn checked(&self, terminals: &[ReplyTerminal]) -> Option<()> {
        let source = terminals
            .iter()
            .find(|t| t.request == self.request && t.reply == self.reply)?;
        if !valid_component_name(&self.field)
            || !terminals.iter().any(|t| t.request == self.next_request)
            || self.linked.checked_add(self.ambiguous)? > source.observed
            || self.max_rounds > crate::matching::MAX_KEYS + 1
            || (self.linked == 0 && self.max_rounds != 0)
            || (self.linked > 0 && !(2..=self.linked.checked_add(1)?).contains(&self.max_rounds))
            || (self.request != self.next_request && self.max_rounds > 2)
            // Each interior round must itself end in the declared source reply.
            || self.max_rounds.saturating_sub(2) > self.outcomes.get(&self.reply).copied().unwrap_or(0)
        {
            return None;
        }
        let mut sum = 0usize;
        for (reply, &count) in &self.outcomes {
            let t = terminals
                .iter()
                .find(|t| t.request == self.next_request && &t.reply == reply)?;
            if count == 0 || count > t.observed {
                return None;
            }
            sum = sum.checked_add(count)?;
        }
        (sum == self.linked).then_some(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ReplyTerminal {
    pub request: String,
    pub reply: String,
    pub action: String,
    pub timeout_ms: u64,
    pub observed: usize,
    pub late: usize,
    pub total: Option<Distribution>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ReplyWait {
    pub pending: usize,
    pub timed_out: usize,
}

impl<T: EventTime> TimingCollector<T> {
    pub(crate) fn for_replies(
        timeout_ms: u64,
        end: Option<T>,
        terminals: Vec<ReplyTerminal>,
        follow: Option<&FollowRule>,
    ) -> Option<Self> {
        if !(1..=TransactionPlan::MAX_REPLY_RULES).contains(&terminals.len())
            || terminals
                .iter()
                .any(|t| t.timeout_ms == 0 || t.timeout_ms > timeout_ms)
        {
            return None;
        }
        let mut report = TimingReport::empty(timeout_ms, end.is_some())?;
        let samples = vec![Vec::new(); terminals.len()];
        report.replies = Some(ReplyTiming {
            terminals,
            follow: follow.map(|rule| FollowReport {
                request: rule.request.clone(),
                reply: rule.reply.clone(),
                next_request: rule.next_request.clone(),
                field: rule.field.clone(),
                chains: Some(super::ChainTiming {
                    policy: super::ChainPolicyReport::from_rule(rule),
                    assertions: rule.assertions.as_deref().map(super::AssertionReport::new),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
        Some(Self {
            end,
            timeout: Duration::from_millis(timeout_ms),
            report,
            samples,
            chain_samples: follow.map(|_| Default::default()),
        })
    }

    pub(crate) fn follow_report(&mut self) -> Option<&mut FollowReport> {
        self.report.replies.as_mut()?.follow.as_mut()
    }

    pub(crate) fn record_reply(
        &mut self,
        index: usize,
        names: (&str, &str),
        rule: ReplyRule,
        start: T,
        end: T,
    ) -> bool {
        let Some(replies) = &mut self.report.replies else {
            self.truncate();
            return false;
        };
        let Some(terminal) = replies.terminals.get_mut(index) else {
            self.truncate();
            return false;
        };
        if (terminal.request.as_str(), terminal.reply.as_str()) != names
            || terminal.action != rule.action.label()
            || terminal.timeout_ms != rule.timeout_ms.unwrap_or(self.report.timeout_ms)
        {
            self.truncate();
            return false;
        }
        let elapsed = end.saturating_elapsed(start);
        if elapsed.as_nanos() > i64::MAX as u128 {
            self.invalid_clock();
            return false;
        }
        let late = usize::from(elapsed > Duration::from_millis(terminal.timeout_ms));
        terminal.observed += 1;
        terminal.late += late;
        match rule.action {
            ReplyAction::Complete => {
                self.report.completed += 1;
                self.report.late += late;
            }
            ReplyAction::Consume => {
                replies.consumed += 1;
                replies.consumed_late += late;
            }
        }
        let used = self.report.completed + replies.consumed;
        if self.report.truncated || used > SAMPLE_BUDGET {
            self.truncate();
        } else {
            // A later flow's single-round sample takes precedence over chain metrics.
            if let (Some(raw), Some(follow)) = (&mut self.chain_samples, &mut replies.follow) {
                raw.reserve(follow, SAMPLE_BUDGET - used, 0);
            }
            self.samples[index].push(elapsed.as_nanos() as u64);
        }
        true
    }

    pub(crate) fn wait_for_reply(&mut self, request: &str, start: T) {
        let Some(replies) = &mut self.report.replies else {
            return self.truncate();
        };
        if !replies.terminals.iter().any(|row| row.request == request) {
            return self.truncate();
        }
        let wait = replies.waits.entry(request.into()).or_default();
        // The terminal is unknown until a compatible reply arrives.
        if expired(self.end, start, self.timeout) {
            wait.timed_out += 1;
            self.report.timed_out += 1;
        } else {
            wait.pending += 1;
            self.report.pending += 1;
        }
    }
}

impl ReplyTiming {
    pub(super) fn valid(&self, report: &TimingReport) -> bool {
        self.checked(report).is_some()
    }

    fn checked(&self, report: &TimingReport) -> Option<()> {
        if !(1..=TransactionPlan::MAX_REPLY_RULES).contains(&self.terminals.len())
            || self.waits.len() > self.terminals.len()
            || report.total.is_some()
            || !report.transitions.is_empty()
        {
            return None;
        }
        let mut complete = (0usize, 0usize);
        let mut consume = (0usize, 0usize);
        let mut previous = None;
        let mut budget = SAMPLE_BUDGET;
        for t in &self.terminals {
            let key = (&t.request, &t.reply);
            if !valid_component_name(&t.request)
                || !valid_component_name(&t.reply)
                || previous.is_some_and(|last| last >= key)
                || !(1..=report.timeout_ms).contains(&t.timeout_ms)
                || t.late > t.observed
            {
                return None;
            }
            previous = Some(key);
            let counts = match t.action.as_str() {
                "complete" => &mut complete,
                "consume" => &mut consume,
                _ => return None,
            };
            counts.0 = counts.0.checked_add(t.observed)?;
            counts.1 = counts.1.checked_add(t.late)?;
            if report.truncated || t.observed == 0 {
                if t.total.is_some() {
                    return None;
                }
                continue;
            }
            let d = t.total.as_ref()?;
            let threshold = u128::from(t.timeout_ms) * 1_000_000;
            if !d.valid(t.observed)
                || (u128::from(d.min_ns) > threshold) != (t.late == t.observed)
                || (u128::from(d.max_ns) > threshold) != (t.late > 0)
            {
                return None;
            }
            budget = budget.checked_sub(d.samples)?;
        }
        let (mut pending, mut timed_out) = (0usize, 0usize);
        for (request, wait) in &self.waits {
            if !self.terminals.iter().any(|t| &t.request == request)
                || wait.pending.checked_add(wait.timed_out)? == 0
            {
                return None;
            }
            pending = pending.checked_add(wait.pending)?;
            timed_out = timed_out.checked_add(wait.timed_out)?;
        }
        complete.0.checked_add(consume.0)?;
        if let Some(follow) = &self.follow {
            if report.truncated && !follow.truncated {
                return None;
            }
            follow.checked(&self.terminals)?;
            if let Some(chains) = &follow.chains {
                chains.checked(follow, budget)?;
                if let Some(assertions) = &chains.assertions {
                    assertions.checked(report, self, follow, chains)?;
                }
                if let Some(policy) = &chains.policy {
                    let source = self
                        .terminals
                        .iter()
                        .find(|t| t.request == follow.request && t.reply == follow.reply)?;
                    policy.checked(chains, follow, source.observed, report.frozen)?;
                }
            }
        }
        (complete == (report.completed, report.late)
            && consume == (self.consumed, self.consumed_late)
            && (pending, timed_out) == (report.pending, report.timed_out))
            .then_some(())
    }
}
