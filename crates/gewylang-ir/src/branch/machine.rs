//! Compile a prefix tree into at most 64 consuming states plus the root.
//! Optional stages and whole-round exits are wired here, not retried at run time.
use super::{BranchMatcher, RepeatEvidence};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use gewylang_contract::{BranchPlan, PhaseRepeat};

#[derive(Clone, Copy)]
pub(super) enum Edge {
    Advance(usize),
    Reject,
}

#[derive(Default)]
pub(super) struct State<'a> {
    pub edges: BTreeMap<&'a str, Edge>,
    pub terminal: Option<&'a str>,
    repeats: Vec<&'a PhaseRepeat>,
}

pub struct BranchMachine<'a> {
    pub(super) states: Vec<State<'a>>,
    pub(super) partition: &'a [String],
    pub(super) fields: BTreeMap<&'a str, super::fields::StageFields<'a>>,
    // One bit per consuming state. The first stage of each round has a unique bit.
    starts: BTreeMap<&'a str, u64>,
}

impl<'a> BranchMachine<'a> {
    pub fn new(plan: &'a BranchPlan) -> Self {
        let mut machine = Self {
            states: vec![State::default()],
            partition: plan.partition(),
            fields: super::fields::compile(plan),
            starts: BTreeMap::new(),
        };
        if !machine.partition.is_empty() {
            for name in plan.phases() {
                machine.fields.entry(name).or_default();
            }
        }
        let mut ids = BTreeMap::new();
        for (terminal, path) in plan.cases() {
            let mut frontier = vec![0];
            let mut blocks = Vec::<&PhaseRepeat>::new();
            let mut rest = path;
            while let Some((phase, tail)) = rest.split_first() {
                let block = plan.repeat_for(phase);
                let width = block.map_or(1, |b| b.phases.len());
                let (body, after) = rest.split_at(width);
                let (min, max) = block.map_or((usize::from(!plan.is_optional(phase)), 1), |b| {
                    (b.min, b.max)
                });
                let mut exits = if min == 0 {
                    frontier.clone()
                } else {
                    Vec::new()
                };
                if block.is_some() {
                    for &id in &frontier {
                        machine.guard(id, body);
                        if min > 0 {
                            machine.guard(id, after);
                        }
                    }
                }
                for round in 1..=max {
                    for (index, name) in body.iter().enumerate() {
                        // Shared prefixes share states; distinct rounds do not.
                        let id = *ids.entry((name.as_str(), round)).or_insert_with(|| {
                            machine.states.push(State::default());
                            machine.states.len() - 1
                        });
                        for &from in &frontier {
                            machine.states[from].edges.insert(name, Edge::Advance(id));
                        }
                        for previous in &blocks {
                            machine.guard(id, &previous.phases);
                        }
                        if block.is_some() {
                            machine.guard(id, body);
                            if index == 0 {
                                *machine.starts.entry(name).or_default() |= 1u64 << (id - 1);
                            }
                            if index + 1 < width || round < min {
                                machine.guard(id, after);
                            }
                        }
                        frontier.clear();
                        frontier.push(id);
                    }
                    if round >= min {
                        exits.push(frontier[0]);
                    }
                }
                if let Some(block) = block {
                    blocks.push(block);
                }
                if tail.is_empty() {
                    let leaf = &mut machine.states[frontier[0]];
                    leaf.terminal = Some(terminal);
                    leaf.repeats = core::mem::take(&mut blocks);
                }
                frontier = exits;
                rest = after;
            }
        }
        machine
    }

    // An actual edge always takes priority over a guard, regardless of case order.
    fn guard(&mut self, id: usize, phases: &'a [String]) {
        for name in phases {
            self.states[id].edges.entry(name).or_insert(Edge::Reject);
        }
    }

    pub(super) fn counts(&self, id: usize, visited: u64) -> Vec<RepeatEvidence> {
        self.states[id]
            .repeats
            .iter()
            .map(|b| RepeatEvidence {
                phases: b.phases.clone(),
                min: b.min,
                max: b.max,
                iterations: (self.starts[b.phases[0].as_str()] & visited).count_ones() as usize,
            })
            .collect()
    }

    pub fn matcher<K: Ord, T: Ord>(&self) -> BranchMatcher<'_, K, T> {
        BranchMatcher {
            machine: self,
            cursors: BTreeMap::new(),
            rejected: Default::default(),
            ambiguous: Default::default(),
            completed: 0,
            overflow: false,
            stop: None,
            missing: 0,
            mismatched: 0,
        }
    }
}
