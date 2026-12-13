//! A host supplies observations, never payloads. Each observation can advance
//! at most one edge, even when several rules matched the same fact.
mod evidence;
mod fields;
mod machine;
mod timing;
pub use evidence::{BranchBatch, BranchOutcome, RepeatEvidence};
pub use machine::BranchMachine;
use machine::Edge;
pub use timing::{BranchTiming, BranchTimingCollector, BranchWait, TerminalTiming};

use crate::matching::MAX_KEYS;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use gewylang_contract::BranchPlan;

pub const MAX_BRANCH_OUTCOMES: usize = MAX_KEYS;
type Partition = [u64; BranchPlan::MAX_KEY_FIELDS];

struct Cursor<T> {
    state: usize,
    visited: u64,
    registers: Option<Box<fields::Registers>>,
    at: T,
    stages: Vec<usize>,
    reversed: bool,
}

enum Stop {
    Complete,
    Ambiguous,
    Truncated,
}

pub struct BranchMatcher<'a, K, T> {
    machine: &'a BranchMachine<'a>,
    cursors: BTreeMap<(K, Partition), Cursor<T>>,
    rejected: BTreeSet<(K, Partition)>,
    ambiguous: BTreeSet<(K, Partition)>,
    completed: usize,
    overflow: bool,
    stop: Option<Stop>,
    missing: usize,
    mismatched: usize,
}

impl<K: Ord, T: Ord> BranchMatcher<'_, K, T> {
    fn conflict(&mut self, key: (K, Partition)) {
        if self.machine.partition.is_empty() {
            self.stop = Some(Stop::Ambiguous);
        } else {
            self.cursors.remove(&key);
            self.ambiguous.insert(key);
        }
    }

    pub fn truncated(&self) -> bool {
        self.overflow || matches!(self.stop, Some(Stop::Truncated))
    }

    /// Supply all stages emitted for one fact together, in observation order.
    /// A partitioned branch can return multiple outcomes over successive calls.
    pub fn observe<'s>(
        &mut self,
        key: K,
        at: T,
        stages: impl IntoIterator<Item = (usize, &'s str)>,
    ) -> Option<BranchOutcome> {
        self.observe_with_fields(key, at, stages, |_, _| None)
    }

    /// Read a selected unsigned field from this fact only. Missing values
    /// do not satisfy any operator, including inequality.
    pub fn observe_with_fields<'s>(
        &mut self,
        key: K,
        at: T,
        stages: impl IntoIterator<Item = (usize, &'s str)>,
        mut read: impl FnMut(&str, &str) -> Option<u64>,
    ) -> Option<BranchOutcome> {
        if self.stop.is_some() {
            return None;
        }
        let machine = self.machine;
        let partitioned = !machine.partition.is_empty();
        let mut stages = stages
            .into_iter()
            .filter(|(_, name)| !partitioned || machine.fields.contains_key(*name))
            .peekable();
        // All stages in this call project the same fact. Read its key only once.
        let mut parts = Partition::default();
        if partitioned {
            let phase = stages.peek()?.1;
            for (slot, field) in machine.partition.iter().enumerate() {
                let Some(value) = read(phase, field) else {
                    self.missing += 1;
                    return None;
                };
                parts[slot] = value;
            }
        }
        let key = (key, parts);
        if self.rejected.contains(&key) || self.ambiguous.contains(&key) {
            return None;
        }
        let full = self.completed + self.cursors.len() + self.rejected.len() + self.ambiguous.len()
            >= MAX_KEYS;
        let mut cursor = self.cursors.get_mut(&key);
        let current = cursor.as_ref().map_or(0, |c| c.state);
        let mut next = None;
        for (index, name) in stages {
            if partitioned && current != 0 && machine.states[0].edges.contains_key(name) {
                // Two open starts have indistinguishable replies. Quarantine just this key.
                self.conflict(key);
                return None;
            }
            let Some(&edge) = self.machine.states[current].edges.get(name) else {
                continue;
            };
            let mut writes = None;
            if let Edge::Advance(_) = edge
                && let Some(program) = self.machine.fields.get(name)
            {
                let registers = cursor.as_ref().and_then(|c| c.registers.as_deref());
                match program.evaluate(registers, |field| read(name, field)) {
                    Ok(values) => writes = values,
                    Err(fields::Miss::Missing) => {
                        self.missing += 1;
                        continue;
                    }
                    Err(fields::Miss::Unequal) => {
                        self.mismatched += 1;
                        continue;
                    }
                }
            }
            if let Some(c) = cursor.as_deref_mut()
                && at < c.at
            {
                c.reversed = true;
                return None;
            }
            if current == 0 && full {
                if partitioned {
                    self.overflow = true;
                } else {
                    self.stop = Some(Stop::Truncated);
                }
                return None;
            }
            if next.replace((index, edge, writes)).is_some() {
                self.conflict(key);
                return None;
            }
        }
        let (index, edge, writes) = next?;
        let (mut trace, mut visited, mut registers) = self
            .cursors
            .remove(&key)
            .map(|c| (c.stages, c.visited, c.registers))
            .unwrap_or_default();
        let Edge::Advance(state) = edge else {
            // A rejected key must not silently restart on a later suffix.
            self.rejected.insert(key);
            return None;
        };
        visited |= 1u64 << (state - 1);
        if trace.last().is_some_and(|&last| index <= last) {
            self.conflict(key);
            return None;
        }
        trace.push(index);
        if let Some(name) = self.machine.states[state].terminal {
            self.completed += 1;
            if !partitioned {
                self.stop = Some(Stop::Complete);
            }
            return Some(BranchOutcome {
                terminal: name.into(),
                repeats: self.machine.counts(state, visited),
                stages: trace,
            });
        }
        if let Some(writes) = writes {
            registers
                .get_or_insert_with(Default::default)
                .commit(writes);
        }
        self.cursors.insert(
            key,
            Cursor {
                registers,
                state,
                visited,
                at,
                stages: trace,
                reversed: false,
            },
        );
        None
    }
}

#[cfg(test)]
mod field_tests;
#[cfg(test)]
mod partition_tests;
#[cfg(test)]
mod repeat_tests;
#[cfg(test)]
mod timing_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use gewylang_contract::{BranchBuilder, BranchPlan};

    pub(super) fn plan() -> BranchPlan {
        let mut builder = BranchBuilder::new("socket").unwrap();
        builder
            .when("ok", &["ask", "wait", "accept", "done"])
            .unwrap();
        builder.when("no", &["ask", "wait", "reject"]).unwrap();
        builder.optional("wait").unwrap();
        builder.finish().unwrap()
    }

    #[test]
    fn optional_is_not_invented_and_paths_cannot_be_spliced() {
        let plan = plan();
        let machine = BranchMachine::new(&plan);
        let mut m = machine.matcher();
        for (i, (key, phase)) in [
            (1, "done"),
            (1, "ask"),
            (2, "reject"),
            (1, "accept"),
            (1, "reject"),
            (2, "done"),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(m.observe(key, i, [(i, phase)]), None);
        }
        assert_eq!(
            m.observe(1, 6, [(6, "done")]),
            Some(BranchOutcome {
                terminal: "ok".into(),
                repeats: Vec::new(),
                stages: vec![1, 3, 6]
            })
        );
        assert_eq!(m.observe(1, 7, [(7, "reject")]), None);

        let mut m = machine.matcher();
        assert_eq!(m.observe(1, 5, [(0, "ask"), (1, "reject")]), None);
        assert_eq!(m.observe(1, 6, [(2, "wait")]), None);
        assert_eq!(m.observe(1, 5, [(3, "reject")]), None);
        assert_eq!(
            m.observe(1, 6, [(4, "reject")]),
            Some(BranchOutcome {
                terminal: "no".into(),
                repeats: Vec::new(),
                stages: vec![0, 2, 4]
            })
        );
    }

    #[test]
    fn ambiguity_and_capacity_are_not_tiebreakers() {
        let plan = plan();
        let machine = BranchMachine::new(&plan);
        for (a, b) in [
            ("accept", "reject"),
            ("reject", "accept"),
            ("wait", "reject"),
        ] {
            let mut m = machine.matcher();
            assert_eq!(m.observe((), 0, [(0, "ask")]), None);
            assert_eq!(m.observe((), 1, [(1, a), (2, b)]), None);
            assert_eq!(m.observe((), 2, [(3, "reject")]), None);
        }
        let mut m = machine.matcher();
        for key in 0..=MAX_KEYS {
            assert_eq!(m.observe(key, key, [(key, "ask")]), None);
        }
        assert_eq!(m.observe(0, 100, [(100, "reject")]), None);
    }
}
