//! Declarative checks on completed paths, independent of host operation names.
use super::{FollowRule, TransactionPlan};
use alloc::{string::String, vec::Vec};
use core::fmt;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LatencyBudget {
    pub total_ms: Option<u64>,
    pub wait_ms: Option<u64>,
    pub gap_ms: Option<u64>,
}

impl LatencyBudget {
    pub fn valid(self) -> bool {
        let limits = [self.total_ms, self.wait_ms, self.gap_ms];
        limits.iter().any(Option::is_some)
            && limits
                .into_iter()
                .flatten()
                .all(|n| (1..=i64::MAX as u64).contains(&n))
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ChainAssertions {
    pub terminals: Vec<String>,
    // A single follow rule fixes every non-final reply, so this is lossless.
    pub paths: Vec<(usize, String)>,
    pub latency: Option<LatencyBudget>,
}

impl FollowRule {
    pub fn required_window_ms(&self) -> Option<u64> {
        let b = self
            .assertions
            .as_ref()
            .and_then(|a| a.latency)
            .unwrap_or_default();
        [self.timeout_ms, b.total_ms, b.wait_ms, b.gap_ms]
            .into_iter()
            .flatten()
            .max()
    }
}

impl TransactionPlan {
    fn eligible_terminal(&self, name: &str) -> bool {
        self.follow().is_some_and(|f| {
            (f.request != f.next_request || name != f.reply)
                && self
                    .replies()
                    .any(|(request, reply, _)| request == f.next_request && reply == name)
        })
    }

    fn checks(&mut self) -> Result<&mut ChainAssertions, &'static str> {
        let follow = self
            .follow
            .as_mut()
            .ok_or("assert requires a preceding follow")?;
        Ok(follow.assertions.get_or_insert_with(Default::default))
    }

    pub fn assert_terminals(&mut self, names: &[impl AsRef<str>]) -> Result<(), &'static str> {
        if !(1..=Self::MAX_REPLY_RULES).contains(&names.len())
            || names.iter().any(|n| !self.eligible_terminal(n.as_ref()))
        {
            return Err("assert terminal requires declared final replies after follow");
        }
        let mut allowed: Vec<String> = names.iter().map(|n| n.as_ref().into()).collect();
        allowed.sort_unstable();
        if allowed.windows(2).any(|w| w[0] == w[1]) {
            return Err("duplicate allowed terminal");
        }
        let checks = self.checks()?;
        if !checks.terminals.is_empty() {
            return Err("declare one terminal assertion with distinct names");
        }
        if checks.paths.iter().any(|(_, name)| !allowed.contains(name)) {
            return Err("asserted path ends outside the allowed terminals");
        }
        checks.terminals = allowed;
        Ok(())
    }

    pub fn assert_path(&mut self, replies: &[impl AsRef<str>]) -> Result<(), &'static str> {
        let rule = self
            .follow()
            .ok_or("assert path requires a preceding follow")?;
        let (last, prefix) = replies.split_last().ok_or("empty asserted path")?;
        if prefix.iter().any(|s| s.as_ref() != rule.reply) {
            return Err("asserted path must follow the declared continuation reply");
        }
        self.add_path(replies.len(), last.as_ref())
    }

    fn add_path(&mut self, rounds: usize, terminal: &str) -> Result<(), &'static str> {
        let rule = self
            .follow()
            .ok_or("assert path requires a preceding follow")?;
        if !(2..=FollowRule::MAX_ROUNDS as usize + 1).contains(&rounds)
            || (rounds > 2 && rule.request != rule.next_request)
            || !self.eligible_terminal(terminal)
        {
            return Err("assert path requires a reachable sequence ending in a final reply");
        }
        let checks = self.checks()?;
        if !checks.terminals.is_empty() && !checks.terminals.iter().any(|n| n == terminal) {
            return Err("asserted path ends outside the allowed terminals");
        }
        if checks.paths.len() == Self::MAX_REPLY_RULES {
            return Err("at most 16 alternative paths");
        }
        let path = (rounds, terminal.into());
        match checks.paths.binary_search(&path) {
            Ok(_) => Err("duplicate asserted path"),
            Err(i) => {
                checks.paths.insert(i, path);
                Ok(())
            }
        }
    }

    pub fn assert_latency(
        &mut self,
        total_ms: Option<u64>,
        wait_ms: Option<u64>,
        gap_ms: Option<u64>,
    ) -> Result<(), &'static str> {
        let budget = LatencyBudget {
            total_ms,
            wait_ms,
            gap_ms,
        };
        if !budget.valid() {
            return Err("assert latency requires positive total_ms, wait_ms or gap_ms");
        }
        let checks = self.checks()?;
        if checks.latency.is_some() {
            return Err("duplicate latency assertion");
        }
        checks.latency = Some(budget);
        Ok(())
    }

    pub(super) fn assertion_label(&mut self, part: &str) -> Result<(), &'static str> {
        let mut fields = part.split(',');
        let invalid = "invalid assertion label";
        match fields.next() {
            Some("terminal") => {
                self.assert_terminals(&fields.take(Self::MAX_REPLY_RULES + 1).collect::<Vec<_>>())
            }
            Some("path") => {
                let rounds = fields.next().ok_or(invalid)?.parse().map_err(|_| invalid)?;
                let terminal = fields.next().ok_or(invalid)?;
                if fields.next().is_some() {
                    return Err(invalid);
                }
                self.add_path(rounds, terminal)
            }
            Some("latency") => {
                let mut limits = LatencyBudget::default();
                for field in fields {
                    let (name, value) = field.split_once('=').ok_or(invalid)?;
                    let slot = match name {
                        "total_ms" => &mut limits.total_ms,
                        "wait_ms" => &mut limits.wait_ms,
                        "gap_ms" => &mut limits.gap_ms,
                        _ => return Err(invalid),
                    };
                    if slot.is_some() {
                        return Err(invalid);
                    }
                    *slot = Some(value.parse().map_err(|_| invalid)?);
                }
                self.assert_latency(limits.total_ms, limits.wait_ms, limits.gap_ms)
            }
            _ => Err(invalid),
        }
    }
}

impl fmt::Display for ChainAssertions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.terminals.is_empty() {
            write!(f, ":!terminal,{}", self.terminals.join(","))?;
        }
        for (rounds, name) in &self.paths {
            write!(f, ":!path,{rounds},{name}")?;
        }
        if let Some(b) = self.latency {
            f.write_str(":!latency")?;
            for (key, value) in [
                ("total_ms", b.total_ms),
                ("wait_ms", b.wait_ms),
                ("gap_ms", b.gap_ms),
            ] {
                if let Some(ms) = value {
                    write!(f, ",{key}={ms}")?;
                }
            }
        }
        Ok(())
    }
}
