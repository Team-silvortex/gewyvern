//! Bounded choice of observed paths. A terminal is a label, not an action.
mod fields;
use super::{Completion, SequenceScope};
use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
pub use fields::CompareOp;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BranchPlan {
    scope: SequenceScope,
    cases: BTreeMap<String, Vec<String>>,
    optional: BTreeSet<String>,
    partition: Vec<String>,
    repeats: BTreeMap<String, PhaseRepeat>,
    phases: Vec<String>,
    fields: fields::Fields,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhaseRepeat {
    pub phases: Vec<String>,
    pub min: usize,
    pub max: usize,
}

pub struct BranchBuilder(BranchPlan);

fn check_name(name: &str) -> Result<(), &'static str> {
    if !super::valid_component_name(name) {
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
            partition: Vec::new(),
            repeats: BTreeMap::new(),
            phases: Vec::new(),
            fields: fields::Fields::default(),
        }))
    }

    pub fn partition(&mut self, fields: &[impl AsRef<str>]) -> Result<(), &'static str> {
        if self.0.scope != SequenceScope::Socket {
            return Err("partition requires branch :socket");
        }
        if !self.0.partition.is_empty() {
            return Err("duplicate partition");
        }
        if !(1..=BranchPlan::MAX_KEY_FIELDS).contains(&fields.len()) {
            return Err("partition requires 1..4 fields");
        }
        let mut names = BTreeSet::new();
        for field in fields {
            check_name(field.as_ref())?;
            if !names.insert(field.as_ref().to_owned()) {
                return Err("duplicate partition field");
            }
        }
        self.0.partition = names.into_iter().collect();
        Ok(())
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

    pub fn repeat(
        &mut self,
        phases: &[impl AsRef<str>],
        min: u64,
        max: u64,
    ) -> Result<(), &'static str> {
        if min > max
            || !(1..=Completion::MAX_PHASES as u64).contains(&max)
            || phases.is_empty()
            || phases.len() > Completion::MAX_PHASES / max as usize
        {
            return Err(
                "repeat requires a nonempty block and 0 <= min <= max, with 1..64 expanded stages",
            );
        }
        let used: usize = self
            .0
            .repeats()
            .map(|block| block.max * block.phases.len())
            .sum();
        if used + phases.len() * max as usize > Completion::MAX_PHASES {
            return Err("expanded repeat blocks exceed 64 observation states");
        }
        let mut names = Vec::with_capacity(phases.len());
        for phase in phases {
            let name = phase.as_ref();
            check_name(name)?;
            if names.iter().any(|p| p == name) || self.0.repeat_for(name).is_some() {
                return Err("repeat blocks cannot overlap, nest or repeat a phase name");
            }
            names.push(name.to_owned());
        }
        self.0.repeats.insert(
            names[0].clone(),
            PhaseRepeat {
                phases: names,
                min: min as usize,
                max: max as usize,
            },
        );
        Ok(())
    }

    pub fn when(&mut self, terminal: &str, phases: &[impl AsRef<str>]) -> Result<(), &'static str> {
        check_name(terminal)?;
        if self.0.cases.contains_key(terminal) {
            return Err("duplicate branch terminal");
        }
        if self.0.cases.len() >= BranchPlan::MAX_TERMINALS
            || !(1..=Completion::MAX_PHASES).contains(&phases.len())
        {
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
        if plan.cases.is_empty()
            || (plan.cases.len() < 2
                && plan.repeats.is_empty()
                && plan.partition.is_empty()
                && plan.comparisons().next().is_none())
        {
            return Err(
                "branch requires at least two when paths or one path with repeat, compare or partition",
            );
        }
        // Each phase has one parent. A leaf cannot also be a prefix;
        // no declaration order or implicit priority resolves a conflict.
        let mut parents = BTreeMap::new();
        let mut leaves = BTreeSet::new();
        let mut start = None;
        for path in plan.cases.values() {
            if !plan.partition.is_empty()
                && (path.len() < 2
                    || plan.is_optional(&path[0])
                    || plan.repeat_for(&path[0]).is_some()
                    || start.replace(&path[0]).is_some_and(|p| p != &path[0]))
            {
                return Err(
                    "partition requires a shared required start outside repeat and a later terminal",
                );
            }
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
        let mut states = parents.len();
        for block in plan.repeats.values() {
            for phase in &block.phases {
                if !parents.contains_key(phase)
                    || leaves.contains(phase)
                    || plan.optional.contains(phase)
                {
                    return Err(
                        "repeat requires non-terminal phases without optional; use min: 0 to skip a block",
                    );
                }
            }
            for path in plan.cases.values() {
                if path.iter().any(|phase| block.phases.contains(phase))
                    && !path
                        .windows(block.phases.len())
                        .any(|slice| slice == block.phases)
                {
                    return Err(
                        "a repeat block must occur intact and in order on each path that uses it",
                    );
                }
            }
            states += block.phases.len() * (block.max - 1);
            if states > Completion::MAX_PHASES {
                return Err("expanded branch exceeds 64 observation states");
            }
        }
        plan.phases = parents.into_keys().cloned().collect();
        plan.validate_fields()?;
        Ok(self.0)
    }
}

impl BranchPlan {
    pub const MAX_TERMINALS: usize = 32;
    pub const MAX_KEY_FIELDS: usize = 4;

    pub fn partition(&self) -> &[String] {
        &self.partition
    }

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

    pub fn repeats(&self) -> impl Iterator<Item = &PhaseRepeat> {
        self.repeats.values()
    }

    pub fn repeat_for(&self, phase: &str) -> Option<&PhaseRepeat> {
        self.repeats()
            .find(|block| block.phases.iter().any(|p| p == phase))
    }

    pub fn required_on_every_path(&self, phase: &str) -> bool {
        !self.is_optional(phase)
            && self.repeat_for(phase).is_none_or(|r| r.min != 0)
            && self
                .cases
                .values()
                .all(|path| path.iter().any(|p| p == phase))
    }

    pub(super) fn from_label(input: &str) -> Option<Self> {
        let mut parts = input.split(':');
        let mut builder = BranchBuilder::new(parts.next()?).ok()?;
        for part in parts {
            if let Some(fields) = part.strip_prefix('+') {
                let names: Vec<_> = fields.split(',').take(Self::MAX_KEY_FIELDS + 1).collect();
                builder.partition(&names).ok()?;
            } else if let Some(name) = part.strip_prefix('?') {
                builder.optional(name).ok()?;
            } else if let Some(binding) = part.strip_prefix('@') {
                let (name, pair) = binding.split_once('=')?;
                let (phase, field) = pair.split_once(',')?;
                builder.bind(phase, field, name).ok()?;
            } else if let Some(test) = part.strip_prefix('!') {
                let (phase, args) = test.split_once('=')?;
                let (field, rest) = args.split_once(',')?;
                let (op, name) = rest.split_once(',')?;
                builder.compare(phase, field, op, name).ok()?;
            } else if let Some(block) = part.strip_prefix('~') {
                let (range, body) = block.split_once('=')?;
                let (min, max) = range.split_once('-')?;
                let phases: Vec<_> = body.split(',').take(Completion::MAX_PHASES + 1).collect();
                builder
                    .repeat(&phases, min.parse().ok()?, max.parse().ok()?)
                    .ok()?;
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
        if !self.partition.is_empty() {
            write!(f, ":+{}", self.partition.join(","))?;
        }
        for phase in &self.optional {
            write!(f, ":?{phase}")?;
        }
        for block in self.repeats() {
            write!(
                f,
                ":~{}-{}={}",
                block.min,
                block.max,
                block.phases.join(",")
            )?;
        }
        for (name, phase, field) in self.bindings() {
            write!(f, ":@{name}={phase},{field}")?;
        }
        for (phase, field, op, name) in self.comparisons() {
            write!(f, ":!{phase}={field},{op},{name}")?;
        }
        for (name, path) in &self.cases {
            write!(f, ":{name}={}", path.join(","))?;
        }
        Ok(())
    }
}
