//! A host supplies observations, never payloads. Each observation can advance
//! at most one edge, even when several rules matched the same fact.
use crate::matching::MAX_KEYS;
use gewylang_contract::BranchPlan;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchOutcome {
    pub terminal: String,
    /// Zero-based positions in the host's original stage list.
    pub stages: Vec<usize>,
}

struct Node<'a> {
    parent: Option<&'a str>,
    optional: bool,
    terminal: Option<&'a str>,
}

pub struct BranchMachine<'a> {
    nodes: BTreeMap<&'a str, Node<'a>>,
}

impl<'a> BranchMachine<'a> {
    pub fn new(plan: &'a BranchPlan) -> Self {
        let mut nodes = BTreeMap::new();
        for (terminal, path) in plan.cases() {
            let mut parent = None;
            for (i, phase) in path.iter().enumerate() {
                nodes.entry(phase.as_str()).or_insert_with(|| Node {
                    parent,
                    optional: plan.is_optional(phase),
                    terminal: (i + 1 == path.len()).then_some(terminal),
                });
                parent = Some(phase.as_str());
            }
        }
        Self { nodes }
    }

    fn reachable(&self, current: Option<&str>, node: &Node<'_>) -> bool {
        let mut parent = node.parent;
        while parent != current {
            let Some(skipped) = parent.and_then(|name| self.nodes.get(name)) else {
                return false;
            };
            if !skipped.optional {
                return false;
            }
            parent = skipped.parent;
        }
        true
    }

    pub fn matcher<K: Ord, T: Ord>(&self) -> BranchMatcher<'_, K, T> {
        BranchMatcher {
            machine: self,
            cursors: BTreeMap::new(),
            stopped: false,
        }
    }
}

struct Cursor<'a, T> {
    phase: &'a str,
    at: T,
    stages: Vec<usize>,
}

pub struct BranchMatcher<'a, K, T> {
    machine: &'a BranchMachine<'a>,
    cursors: BTreeMap<K, Cursor<'a, T>>,
    stopped: bool,
}

impl<K: Ord, T: Ord> BranchMatcher<'_, K, T> {
    /// Supply all stages emitted for one fact together, in observation order.
    /// Conflicting edges or excess keys leave this flow unclassified.
    pub fn observe<'s>(
        &mut self,
        key: K,
        at: T,
        stages: impl IntoIterator<Item = (usize, &'s str)>,
    ) -> Option<BranchOutcome> {
        if self.stopped {
            return None;
        }
        let cursor = self.cursors.get(&key);
        if cursor.is_some_and(|c| at < c.at) {
            return None;
        }
        let mut next = None;
        for (index, name) in stages {
            let Some((&phase, node)) = self.machine.nodes.get_key_value(name) else {
                continue;
            };
            if self.machine.reachable(cursor.map(|c| c.phase), node)
                && next.replace((index, phase, node.terminal)).is_some()
            {
                self.stopped = true;
                return None;
            }
        }
        let (index, phase, terminal) = next?;
        if cursor.is_none() && self.cursors.len() >= MAX_KEYS {
            self.stopped = true;
            return None;
        }
        let mut trace = match self.cursors.remove(&key) {
            Some(c) => c.stages,
            None => Vec::new(),
        };
        if trace.last().is_some_and(|&last| index <= last) {
            self.stopped = true;
            return None;
        }
        trace.push(index);
        if let Some(name) = terminal {
            self.stopped = true;
            return Some(BranchOutcome {
                terminal: name.into(),
                stages: trace,
            });
        }
        self.cursors.insert(
            key,
            Cursor {
                phase,
                at,
                stages: trace,
            },
        );
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gewylang_contract::BranchBuilder;

    fn plan() -> BranchPlan {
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
