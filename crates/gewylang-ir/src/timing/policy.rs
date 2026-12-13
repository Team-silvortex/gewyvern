//! Independent observation limits on a linked path, never a retry or cancellation.
use super::{ChainTiming, FollowReport};
use alloc::{boxed::Box, vec::Vec};
use gewylang_contract::FollowRule;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum ChainWait {
    AwaitRequest,
    AwaitReply,
}

impl ChainWait {
    pub fn label(self) -> &'static str {
        match self {
            Self::AwaitRequest => "await_request",
            Self::AwaitReply => "await_reply",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ChainTimeout {
    pub round: usize,
    pub phase: ChainWait,
    pub late: usize,
    pub timed_out: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct ChainPolicyReport {
    pub timeout_ms: Option<u64>,
    pub max_rounds: Option<u64>,
    pub pending: usize,
    pub timed_out: usize,
    pub late: usize,
    pub over_limit: usize,
    pub attributions: Vec<ChainTimeout>,
}

impl ChainPolicyReport {
    pub(super) fn from_rule(rule: &FollowRule) -> Option<Box<Self>> {
        (rule.timeout_ms.is_some() || rule.max_rounds.is_some()).then(|| {
            Box::new(Self {
                timeout_ms: rule.timeout_ms,
                max_rounds: rule.max_rounds,
                ..Default::default()
            })
        })
    }

    pub(crate) fn observe(&mut self, finished: bool, breach: Option<(usize, ChainWait)>) {
        let Some((round, phase)) = breach else {
            self.pending += usize::from(!finished);
            return;
        };
        let rows = &mut self.attributions;
        let i = rows
            .binary_search_by_key(&(round, phase), |r| (r.round, r.phase))
            .unwrap_or_else(|i| {
                rows.insert(
                    i,
                    ChainTimeout {
                        round,
                        phase,
                        late: 0,
                        timed_out: 0,
                    },
                );
                i
            });
        if finished {
            self.late += 1;
            rows[i].late += 1;
        } else {
            self.timed_out += 1;
            rows[i].timed_out += 1;
        }
    }

    pub(super) fn checked(
        &self,
        chains: &ChainTiming,
        follow: &FollowReport,
        sources: usize,
        frozen: bool,
    ) -> Option<()> {
        FollowRule::validate_limits(self.timeout_ms, self.max_rounds).ok()?;
        let unresolved = self.pending.checked_add(self.timed_out)?;
        let eligible = chains.completed.checked_add(unresolved)?;
        if (self.timeout_ms.is_none() && self.max_rounds.is_none())
            || (self.timeout_ms.is_none() && (self.timed_out != 0 || self.late != 0))
            || (!frozen && self.timed_out != 0)
            || self.late > chains.completed
            || eligible > sources
            || self.over_limit > chains.completed.checked_add(chains.open)?
            || (self.over_limit > 0
                && self.max_rounds.is_none_or(|n| {
                    n as usize > follow.max_rounds
                        || (n as usize == follow.max_rounds && chains.open == 0)
                }))
            || (self.over_limit == 0
                && chains.partial == 0
                && self
                    .max_rounds
                    .is_some_and(|n| (n as usize) < follow.max_rounds))
        {
            return None;
        }
        if let Some(limit) = self.timeout_ms
            && !follow.truncated
        {
            chains.check_exceeded(limit, self.late, |t| t.total.as_ref())?;
        }
        let mut last = None;
        let (mut late, mut timed_out) = (0usize, 0usize);
        for row in &self.attributions {
            let key = (row.round, row.phase);
            if last.is_some_and(|k| k >= key)
                || row.round == 0
                || row.round > crate::matching::MAX_KEYS + 1
                || (row.round == 1 && row.phase == ChainWait::AwaitRequest)
                || (row.late > 0 && row.round > follow.max_rounds)
                || (row.timed_out > 0 && row.round > follow.max_rounds.max(1) + 1)
                || (row.late == 0 && row.timed_out == 0)
            {
                return None;
            }
            last = Some(key);
            late = late.checked_add(row.late)?;
            timed_out = timed_out.checked_add(row.timed_out)?;
        }
        (late == self.late && timed_out == self.timed_out).then_some(())
    }
}
