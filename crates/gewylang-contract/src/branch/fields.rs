//! Portable declarations only. Hosts decide which unsigned fields a stage exposes.
use super::{BranchBuilder, BranchPlan, check_name};
use alloc::collections::BTreeMap;
use alloc::string::String;
use core::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CompareOp {
    pub fn test(self, current: u64, bound: u64) -> bool {
        match self {
            Self::Eq => current == bound,
            Self::Ne => current != bound,
            Self::Lt => current < bound,
            Self::Le => current <= bound,
            Self::Gt => current > bound,
            Self::Ge => current >= bound,
        }
    }
}

impl fmt::Display for CompareOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Eq => "eq",
            Self::Ne => "ne",
            Self::Lt => "lt",
            Self::Le => "le",
            Self::Gt => "gt",
            Self::Ge => "ge",
        })
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Fields {
    bindings: BTreeMap<String, (String, String)>,
    comparisons: BTreeMap<(String, String, String), CompareOp>,
}

impl BranchBuilder {
    pub fn bind(&mut self, phase: &str, field: &str, name: &str) -> Result<(), &'static str> {
        for part in [phase, field, name] {
            check_name(part)?;
        }
        let bindings = &mut self.0.fields.bindings;
        if bindings.len() >= BranchPlan::MAX_BINDINGS {
            return Err("branch exceeds 8 field bindings");
        }
        if bindings.contains_key(name) {
            return Err("duplicate branch variable");
        }
        bindings.insert(name.into(), (phase.into(), field.into()));
        Ok(())
    }

    pub fn compare(
        &mut self,
        phase: &str,
        field: &str,
        op: &str,
        name: &str,
    ) -> Result<(), &'static str> {
        for part in [phase, field, name] {
            check_name(part)?;
        }
        let op = match op {
            "eq" => CompareOp::Eq,
            "ne" => CompareOp::Ne,
            "lt" => CompareOp::Lt,
            "le" => CompareOp::Le,
            "gt" => CompareOp::Gt,
            "ge" => CompareOp::Ge,
            _ => return Err("compare requires eq, ne, lt, le, gt or ge"),
        };
        let comparisons = &mut self.0.fields.comparisons;
        if comparisons.len() >= 16 {
            return Err("branch exceeds 16 field comparisons");
        }
        let key = (phase.into(), field.into(), name.into());
        if comparisons.contains_key(&key) {
            return Err("duplicate comparison for field and variable");
        }
        comparisons.insert(key, op);
        Ok(())
    }
}

impl BranchPlan {
    pub const MAX_BINDINGS: usize = 8;

    /// (variable, source phase, field) in canonical register order.
    pub fn bindings(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.fields
            .bindings
            .iter()
            .map(|(name, (phase, field))| (name.as_str(), phase.as_str(), field.as_str()))
    }

    /// (target phase, current field, operator, variable).
    pub fn comparisons(&self) -> impl Iterator<Item = (&str, &str, CompareOp, &str)> {
        self.fields
            .comparisons
            .iter()
            .map(|((phase, field, name), op)| (phase.as_str(), field.as_str(), *op, name.as_str()))
    }

    pub(super) fn validate_fields(&self) -> Result<(), &'static str> {
        for (name, phase, _) in self.bindings() {
            if self.is_optional(phase) || !self.phases.iter().any(|p| p == phase) {
                return Err("bind requires a non-optional phase on a declared path");
            }
            if !self
                .comparisons()
                .any(|(_, _, _, variable)| variable == name)
            {
                return Err("branch variable is never compared");
            }
        }
        for (target, _, _, name) in self.comparisons() {
            let (source, _) = self
                .fields
                .bindings
                .get(name)
                .ok_or("compare references an unknown variable")?;
            if !self.phases.iter().any(|p| p == target) {
                return Err("compare requires a phase on a declared path");
            }
            for (_, path) in self.cases() {
                if let Some(index) = path.iter().position(|p| p == target)
                    && !path[..index].contains(source)
                {
                    return Err("bind must precede compare on every path using the variable");
                }
            }
            if let Some(block) = self.repeat_for(source)
                && !block.phases.iter().any(|p| p == target)
            {
                return Err("a repeat-local variable cannot escape its round");
            }
        }
        Ok(())
    }
}
