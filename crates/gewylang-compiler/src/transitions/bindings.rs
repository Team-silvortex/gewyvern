//! Declarations describe a finite alphabet, not arbitrary Rust syntax.
use super::{PipelineCall, SyntaxError, Transition};
use std::collections::{BTreeMap, BTreeSet};

mod rust;

pub(super) struct Bindings<'a>(Vec<Declaration<'a>>);

struct Declaration<'a> {
    kind: &'a str,
    ty: String,
    mode: &'a str,
    keys: Vec<&'a str>,
    members: Vec<(&'a str, &'a str)>,
}

fn ident(name: &str, event: bool) -> Result<String, &'static str> {
    let snake = |s: &str| {
        s.split('_').all(|word| {
            word.starts_with(|c: char| c.is_ascii_lowercase())
                && word
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
    };
    if name.len() > 64
        || !(snake(name)
            || event && snake(&name.to_ascii_lowercase()) && name == name.to_ascii_uppercase())
    {
        return Err("expected a snake_case name or an uppercase event");
    }
    let rust = rust::pascal(name);
    if matches!(rust.as_str(), "Self" | "Crate" | "Super") {
        return Err("reserved binding name");
    }
    Ok(rust)
}

fn split(arg: &str) -> Result<(&str, &str), &'static str> {
    let body = arg.strip_prefix(':').ok_or("expected a declaration atom")?;
    Ok(body.split_once('.').unwrap_or((body, "")))
}

impl<'a> Declaration<'a> {
    fn parse(call: &'a PipelineCall) -> Result<Self, &'static str> {
        let kind = call.name.as_str();
        let (keys, ty, mode, values) = match (kind, call.args.as_slice()) {
            ("events", values) => (vec![], "stage", "", values),
            ("facts", values) => (vec![], "fact", "", values),
            ("states", [ty, values @ ..]) => {
                let (ty, mode) = split(ty)?;
                (vec!["next"], ty, mode, values)
            }
            ("effect" | "counters", [output, ty, values @ ..]) => {
                let (ty, mode) = split(ty)?;
                let names = output.strip_prefix(':').ok_or("expected an output name")?;
                let keys = names.split('.').collect::<Vec<_>>();
                if keys.len() > 4 || kind != "counters" && keys.len() != 1 {
                    return Err("too many output aliases");
                }
                for key in &keys {
                    ident(key, false)?;
                }
                (keys, ty, mode, values)
            }
            _ => return Err("expected events, states, facts, effect or counters before on"),
        };
        let ty = ident(ty, false)?;
        match (kind, mode) {
            ("effect", "host") if values.is_empty() => {}
            (_, "") | ("states", "tag") | ("states" | "effect", "default") => {}
            _ => return Err("invalid binding mode"),
        }
        let mut decl = Self {
            kind,
            ty,
            mode,
            keys,
            members: Vec::new(),
        };
        if mode != "host" {
            decl.extend(values)?;
        }
        Ok(decl)
    }

    fn extend(&mut self, values: &'a [String]) -> Result<(), &'static str> {
        if self.mode == "host" || values.is_empty() || self.members.len() + values.len() > 64 {
            return Err("expected 1..64 members on a local declaration");
        }
        for value in values {
            let (name, storage) = split(value)?;
            match (self.kind, storage) {
                ("facts", _) if matches!(name, "orphan" | "gap" | "missing" | "command") => {
                    return Err("a reserved guard cannot be a fact");
                }
                ("facts", _) if self.members.last().is_some_and(|(_, s)| *s == "host") => {
                    return Err("host fact must come last");
                }
                ("facts", "host") | ("counters", "total" | "bytes" | "host") | (_, "") => {}
                _ => return Err("invalid member storage"),
            }
            ident(name, self.kind == "events")?;
            if self
                .members
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(name))
            {
                return Err("duplicate member or colliding Rust variants");
            }
            self.members.push((name, storage));
        }
        Ok(())
    }

    fn accepts(&self, name: &str) -> bool {
        self.mode == "host" || self.members.contains(&(name, ""))
    }
}

fn located(call: &PipelineCall, why: &str) -> SyntaxError {
    SyntaxError::InvalidValue(why.into()).at_line_column(call.line_no, Some(call.column_no))
}

impl<'a> Bindings<'a> {
    pub(super) fn parse(calls: &'a [PipelineCall], line: usize) -> Result<Self, SyntaxError> {
        // Multiple fields may share one borrowed host type. No generated
        // declaration may shadow that type (or vice versa), even on a continuation.
        let mut names = BTreeMap::new();
        let mut outputs = BTreeSet::new();
        let mut decls = Vec::new();
        for group in calls.chunk_by(|_, next| next.name == "members") {
            let head = &group[0];
            let error = |why: &str| located(head, why);
            if decls.len() == 16 {
                return Err(error("at most 16 declarations"));
            }
            let mut d = Declaration::parse(head).map_err(error)?;
            let mut reserve = |name: String, host: bool, call: &PipelineCall| {
                if matches!(name.as_str(), "Decision" | "BoundRule" | "BoundState")
                    || names
                        .insert(name, host)
                        .is_some_and(|prior| !(host && prior))
                {
                    return Err(located(
                        call,
                        "duplicate binding type or conflicting host alias",
                    ));
                }
                Ok(())
            };
            reserve(d.ty.clone(), d.mode == "host", head)?;
            if d.kind == "counters" {
                reserve(rust::pascal(d.keys[0]), false, head)?;
            }
            if d.keys.iter().any(|k| !outputs.insert(*k)) {
                return Err(error("duplicate binding output"));
            }
            let mut start = 0;
            for call in group {
                if call.name == "members" {
                    d.extend(&call.args).map_err(|e| located(call, e))?;
                }
                for &(name, storage) in &d.members[start..] {
                    if storage == "host" {
                        reserve(rust::pascal(name), true, call)?;
                    }
                }
                start = d.members.len();
            }
            if d.kind == "counters" && d.members.iter().all(|(_, s)| !s.is_empty()) {
                return Err(error("expected a writable counter"));
            }
            decls.push(d);
        }
        if !["events", "states"]
            .iter()
            .all(|kind| decls.iter().any(|d| d.kind == *kind))
        {
            return Err(SyntaxError::InvalidValue(
                "expected events and states declarations".into(),
            )
            .at_line(line));
        }
        Ok(Self(decls))
    }

    pub(super) fn check(&self, row: &Transition<'_>) -> Result<(), &'static str> {
        let by_kind = |kind: &str| self.0.iter().find(|d| d.kind == kind);
        if !by_kind("events").is_some_and(|d| d.accepts(row.event)) {
            return Err("undeclared event");
        }
        for guard in &row.guards {
            match guard.split_once('.') {
                Some(("state" | "unless", value))
                    if !by_kind("states").is_some_and(|d| d.accepts(value)) =>
                {
                    return Err("undeclared state");
                }
                None if !matches!(*guard, "command" | "missing" | "orphan" | "gap")
                    && !by_kind("facts").is_some_and(|d| {
                        d.accepts(guard) || d.members.iter().any(|(_, s)| *s == "host")
                    }) =>
                {
                    return Err("undeclared fact");
                }
                _ => {}
            }
        }
        for (key, value) in &row.outputs {
            let binding = self
                .0
                .iter()
                .find(|d| d.keys.contains(key))
                .ok_or("undeclared output")?;
            if binding.mode == "host" {
                ident(value, false)?;
            }
            if !binding.accepts(value) {
                return Err("undeclared output value or host-owned field");
            }
        }
        Ok(())
    }
}
