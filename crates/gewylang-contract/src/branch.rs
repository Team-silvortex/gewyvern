//! Bounded choice of observed paths. A terminal is a label, not an action.
use super::{Completion, SequenceScope};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BranchPlan {
    scope: SequenceScope,
    cases: BTreeMap<String, Vec<String>>,
    optional: BTreeSet<String>,
    phases: Vec<String>,
}

pub struct BranchBuilder(BranchPlan);

fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err("branch names require 1..128 letters, digits, underscores, dots or hyphens");
    }
    Ok(())
}

impl BranchBuilder {
    pub fn new(scope: &str) -> Result<Self, &'static str> {
        let scope = match scope {
            "flow" => SequenceScope::Flow,
            "socket" => SequenceScope::Socket,
            _ => return Err("branch requires flow or socket scope"),
        };
        Ok(Self(BranchPlan {
            scope,
            cases: BTreeMap::new(),
            optional: BTreeSet::new(),
            phases: Vec::new(),
        }))
    }

    pub fn optional(&mut self, name: &str) -> Result<(), &'static str> {
        check_name(name)?;
        if self.0.optional.len() >= Completion::MAX_PHASES {
            return Err("too many optional phases");
        }
        if !self.0.optional.insert(name.to_owned()) {
            return Err("duplicate optional phase");
        }
        Ok(())
    }

    pub fn when(&mut self, terminal: &str, phases: &[impl AsRef<str>]) -> Result<(), &'static str> {
        check_name(terminal)?;
        if self.0.cases.contains_key(terminal) {
            return Err("duplicate branch terminal");
        }
        if self.0.cases.len() >= 32 || !(1..=Completion::MAX_PHASES).contains(&phases.len()) {
            return Err("branch permits at most 32 terminals with 1..64 phases each");
        }
        let mut names = Vec::with_capacity(phases.len());
        for phase in phases {
            let name = phase.as_ref();
            check_name(name)?;
            if names.iter().any(|p| p == name) {
                return Err("repeated phase in branch path");
            }
            names.push(name.to_owned());
        }
        self.0.cases.insert(terminal.to_owned(), names);
        Ok(())
    }

    pub fn finish(mut self) -> Result<BranchPlan, &'static str> {
        let plan = &mut self.0;
        if plan.cases.len() < 2 {
            return Err("branch requires at least two when paths");
        }
        // Each phase has one parent. A leaf cannot also be a prefix;
        // no declaration order or implicit priority resolves a conflict.
        let mut parents = BTreeMap::new();
        let mut leaves = BTreeSet::new();
        for path in plan.cases.values() {
            let mut parent = None;
            for phase in path {
                if let Some(previous) = parents.insert(phase, parent)
                    && previous != parent
                {
                    return Err("branch paths may share a prefix but not rejoin");
                }
                parent = Some(phase);
            }
            let leaf = path.last().ok_or("empty branch path")?;
            if !leaves.insert(leaf) || plan.optional.contains(leaf) {
                return Err("branch terminal phases must be distinct and required");
            }
        }
        if parents.len() > Completion::MAX_PHASES {
            return Err("branch exceeds 64 distinct phases");
        }
        if parents
            .values()
            .flatten()
            .any(|parent| leaves.contains(parent))
        {
            return Err("branch terminal cannot be a prefix of another path");
        }
        if plan
            .optional
            .iter()
            .any(|phase| !parents.contains_key(phase))
        {
            return Err("optional phase is not used in any branch");
        }
        plan.phases = parents.into_keys().cloned().collect();
        Ok(self.0)
    }
}

impl BranchPlan {
    pub fn valid_name(name: &str) -> bool {
        check_name(name).is_ok()
    }

    pub fn scope(&self) -> SequenceScope {
        self.scope
    }
    pub fn phases(&self) -> &[String] {
        &self.phases
    }
    pub fn cases(&self) -> impl Iterator<Item = (&str, &[String])> {
        self.cases
            .iter()
            .map(|(terminal, phases)| (terminal.as_str(), phases.as_slice()))
    }
    pub fn is_optional(&self, phase: &str) -> bool {
        self.optional.contains(phase)
    }

    pub fn required_on_every_path(&self, phase: &str) -> bool {
        !self.is_optional(phase)
            && self
                .cases
                .values()
                .all(|path| path.iter().any(|p| p == phase))
    }

    pub(super) fn from_label(input: &str) -> Option<Self> {
        let mut parts = input.split(':');
        let mut builder = BranchBuilder::new(parts.next()?).ok()?;
        for part in parts {
            if let Some(name) = part.strip_prefix('?') {
                builder.optional(name).ok()?;
            } else {
                let (name, path) = part.split_once('=')?;
                let phases: Vec<_> = path.split(',').take(Completion::MAX_PHASES + 1).collect();
                builder.when(name, &phases).ok()?;
            }
        }
        let plan = builder.finish().ok()?;
        (plan.to_string().strip_prefix("branch:") == Some(input)).then_some(plan)
    }
}

impl fmt::Display for BranchPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.scope {
            SequenceScope::Flow => "branch:flow",
            SequenceScope::Socket => "branch:socket",
        })?;
        for phase in &self.optional {
            write!(f, ":?{phase}")?;
        }
        for (name, path) in &self.cases {
            write!(f, ":{name}={}", path.join(","))?;
        }
        Ok(())
    }
}
