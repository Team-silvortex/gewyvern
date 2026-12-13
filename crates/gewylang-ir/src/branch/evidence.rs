use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use gewylang_contract::{BranchPlan, Completion};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct BranchBatch {
    pub outcomes: Vec<BranchOutcome>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct RepeatEvidence {
    pub phases: Vec<String>,
    pub min: usize,
    pub max: usize,
    pub iterations: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "std",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct BranchOutcome {
    pub terminal: String,
    /// Zero-based positions in the host's original stage list.
    pub stages: Vec<usize>,
    #[cfg_attr(feature = "std", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub repeats: Vec<RepeatEvidence>,
}

impl BranchOutcome {
    /// Check the recorded spans without requiring source code at replay time.
    pub fn valid_trace(&self, phases: &[&str]) -> bool {
        if !BranchPlan::valid_name(&self.terminal)
            || !(1..=Completion::MAX_PHASES).contains(&phases.len())
            || phases.len() != self.stages.len()
            || self.repeats.len() >= Completion::MAX_PHASES
        {
            return false;
        }
        let mut expanded = 0;
        let mut members = BTreeMap::new();
        for (i, block) in self.repeats.iter().enumerate() {
            if block.phases.is_empty()
                || block.max == 0
                || !(block.min..=block.max).contains(&block.iterations)
                || block.max > (Completion::MAX_PHASES - expanded) / block.phases.len()
            {
                return false;
            }
            expanded += block.max * block.phases.len();
            for phase in &block.phases {
                if !BranchPlan::valid_name(phase) || members.insert(phase.as_str(), i).is_some() {
                    return false;
                }
            }
        }
        let mut seen = BTreeSet::new();
        let mut expected = self
            .repeats
            .iter()
            .enumerate()
            .filter(|(_, b)| b.iterations > 0);
        let mut rest = phases;
        while let Some((&phase, tail)) = rest.split_first() {
            if let Some(&i) = members.get(phase) {
                let Some((index, block)) = expected.next() else {
                    return false;
                };
                if index != i {
                    return false;
                }
                for _ in 0..block.iterations {
                    if rest
                        .get(..block.phases.len())
                        .is_none_or(|names| names != block.phases.as_slice())
                    {
                        return false;
                    }
                    rest = &rest[block.phases.len()..];
                }
                if rest.is_empty() {
                    return false;
                } // A leaf is never in a loop.
            } else {
                if !BranchPlan::valid_name(phase) || !seen.insert(phase) {
                    return false;
                }
                rest = tail;
            }
        }
        expected.next().is_none() && expanded + seen.len() <= Completion::MAX_PHASES
    }
}
