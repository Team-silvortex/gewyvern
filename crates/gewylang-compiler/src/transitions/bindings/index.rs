//! A scope selects columns, not a key prefix. A publication and a reply
//! can therefore choose different inputs but reach the same owner.
use super::{Declaration, PipelineCall, SyntaxError, ident, located, split};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Slot,
    Resettable,
    Unique,
    Claim,
}

pub(super) struct Index<'a> {
    pub name: &'a str,
    pub mode: Mode,
    pub inputs: Vec<(&'a str, String)>,
    pub scope: Option<String>,
    pub columns: Vec<(String, bool)>,
    pub arms: Vec<(&'a str, Vec<&'a str>)>,
}

impl<'a> Index<'a> {
    pub fn slot(&self) -> bool {
        matches!(self.mode, Mode::Slot | Mode::Resettable)
    }

    pub(super) fn parse(
        calls: &'a [PipelineCall],
        decls: &[Declaration<'_>],
        mut reserve: impl FnMut(String, bool) -> Result<(), SyntaxError>,
    ) -> Result<Self, SyntaxError> {
        let head = &calls[0];
        let error = |why: &str| located(head, why);
        let [label, fields @ ..] = head.args.as_slice() else {
            return Err(error("missing index name"));
        };
        let (name, mode) = split(label).map_err(error)?;
        reserve(ident(name).map_err(error)?, false)?;
        let mode = match mode {
            "slot" => Mode::Slot,
            "resettable" => Mode::Resettable,
            "unique" => Mode::Unique,
            "claim" => Mode::Claim,
            _ => return Err(error("unknown index mode")),
        };
        if !(1..=4).contains(&fields.len()) || mode == Mode::Unique && fields.len() != 1 {
            return Err(error("expected 1..4 inputs or one unique alias"));
        }
        let mut plan = Self {
            name,
            mode,
            inputs: vec![],
            scope: None,
            columns: vec![],
            arms: vec![],
        };
        if plan.slot() && !decls.iter().any(|d| d.kind == "binding") {
            return Err(error("slot requires a preceding binding declaration"));
        }
        for field in fields {
            let (key, storage) = split(field).map_err(error)?;
            let alias = ident(key).map_err(error)?;
            if key == "none" || plan.inputs.iter().any(|(k, _)| *k == key) {
                return Err(error("duplicate or reserved index input"));
            }
            let ty = match storage {
                "u8" | "u16" | "u32" | "u64" | "usize" | "bool" => storage.to_owned(),
                _ => {
                    let host = match storage.strip_prefix("host.") {
                        Some(ty) => ident(ty).map_err(error)?,
                        None if storage == "host" => alias,
                        None => return Err(error("invalid index type")),
                    };
                    reserve(host.clone(), true)?;
                    host
                }
            };
            plan.inputs.push((key, ty));
        }
        if calls.len() > 1 {
            plan.project(&calls[1..], decls)?;
        }
        Ok(plan)
    }

    fn project(
        &mut self,
        calls: &'a [PipelineCall],
        decls: &[Declaration<'_>],
    ) -> Result<(), SyntaxError> {
        let first = &calls[0];
        let error = |why: &str| located(first, why);
        if !self.slot() {
            return Err(error("by requires a preceding slot index"));
        }
        let mut selector = None;
        let mut used = [false; 4];
        for call in calls {
            let error = |why: &str| located(call, why);
            if call.name != "by"
                || !(2..=5).contains(&call.args.len())
                || call.args.len() != first.args.len()
            {
                return Err(error("expected by rows with 1..4 equal-width key columns"));
            }
            let (output, variant) = split(&call.args[0]).map_err(error)?;
            let Some(effect) = decls
                .iter()
                .find(|d| d.kind == "effect" && d.mode != "host" && d.keys[0] == output)
            else {
                return Err(error("expected a preceding local scope effect"));
            };
            if selector
                .replace(effect)
                .is_some_and(|d| d.keys[0] != output)
                || !effect.accepts(variant)
                || self.arms.iter().any(|(v, _)| *v == variant)
            {
                return Err(error("mismatched or duplicate scope variant"));
            }
            self.columns
                .resize_with(call.args.len() - 1, Default::default);
            let mut row = Vec::new();
            for (atom, (ty, optional)) in call.args[1..].iter().zip(&mut self.columns) {
                let input = atom
                    .strip_prefix(':')
                    .ok_or_else(|| error("expected an index input"))?;
                if input == "none" {
                    *optional = true;
                } else {
                    let Some(i) = self.inputs.iter().position(|(k, _)| *k == input) else {
                        return Err(error("unknown projection input"));
                    };
                    let t = &self.inputs[i].1;
                    if row.contains(&input) || !ty.is_empty() && ty != t {
                        return Err(error("repeated input or incompatible key column"));
                    }
                    ty.clone_from(t);
                    used[i] = true;
                }
                row.push(input);
            }
            if row.iter().all(|&k| k == "none") {
                return Err(error("empty projection"));
            }
            self.arms.push((variant, row));
        }
        let Some(effect) = selector.filter(|d| d.members.len() == self.arms.len()) else {
            return Err(error("incomplete scope projection"));
        };
        if used[..self.inputs.len()].contains(&false)
            || self.columns.iter().any(|(t, _)| t.is_empty())
        {
            return Err(error("unused input or empty key column"));
        }
        self.scope = Some(effect.ty.clone());
        Ok(())
    }
}
