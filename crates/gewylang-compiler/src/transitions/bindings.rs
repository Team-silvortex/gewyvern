//! Declarations describe a finite alphabet, not arbitrary Rust syntax.
use super::{PipelineCall, SyntaxError, Transition, TransitionProfile};
use std::collections::{BTreeMap, BTreeSet};

mod index;
mod rust;

pub(super) struct Bindings<'a> {
    declarations: Vec<Declaration<'a>>,
    indexes: Vec<index::Index<'a>>,
    profile: Option<TransitionProfile<'a>>,
}

// Only declared names reach the emitter. A host fact is resolved to a Rust
// variant by the host's compiler; it is not a late-bound report string.
pub(super) enum Guard<'a> {
    State(&'a str),
    Unless(&'a str),
    Cause(&'a str),
    Fact(&'a str),
    HostFact(&'a str, &'a str),
    Orphan,
    Missing,
    Gap,
}

struct Declaration<'a> {
    kind: &'a str,
    ty: String,
    mode: &'a str,
    keys: Vec<&'a str>,
    members: Vec<(&'a str, &'a str)>,
    variants: BTreeSet<String>,
}

fn ident(name: &str) -> Result<String, &'static str> {
    member_ident(name, "")
}

fn member_ident(name: &str, kind: &str) -> Result<String, &'static str> {
    let snake = |s: &str| {
        s.split('_').enumerate().all(|(index, word)| {
            // A report field may include a numeric code (e.g. status_200).
            if kind == "counters"
                && index > 0
                && !word.is_empty()
                && word.bytes().all(|b| b.is_ascii_digit())
            {
                return true;
            }
            word.starts_with(|c: char| c.is_ascii_lowercase())
                && word
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
    };
    if name.len() > 64
        || !(snake(name)
            || kind == "events"
                && snake(&name.to_ascii_lowercase())
                && name == name.to_ascii_uppercase())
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
            ("binding", values) => (vec!["bind"], "binding", "default", values),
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
                    ident(key)?;
                }
                (keys, ty, mode, values)
            }
            _ => {
                return Err(
                    "expected events, states, facts, effect, counters, binding or index before on",
                );
            }
        };
        let ty = ident(ty)?;
        match (kind, mode) {
            ("effect", "host") if values.is_empty() => {}
            (_, "") | ("states", "tag") | ("states" | "effect" | "binding", "default") => {}
            _ => return Err("invalid binding mode"),
        }
        let mut decl = Self {
            kind,
            ty,
            mode,
            keys,
            members: Vec::new(),
            variants: BTreeSet::new(),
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
                ("binding", "") if !matches!(name, "keep" | "replace" | "taint" | "release") => {
                    return Err("unknown binding operation");
                }
                ("facts", _) if matches!(name, "orphan" | "gap" | "missing" | "command") => {
                    return Err("a reserved guard cannot be a fact");
                }
                ("facts", _) if self.members.last().is_some_and(|(_, s)| *s == "host") => {
                    return Err("host fact must come last");
                }
                ("facts", "host") | ("counters", "total" | "bytes" | "host") | (_, "") => {}
                _ => return Err("invalid member storage"),
            }
            // Compare the emitted names, also across continuation lines:
            // status_200 and status200 both become Status200.
            if !self.variants.insert(member_ident(name, self.kind)?) {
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
    pub(super) fn parse(
        calls: &'a [PipelineCall],
        line: usize,
        profile: Option<TransitionProfile<'a>>,
    ) -> Result<Self, SyntaxError> {
        // Multiple fields may share one borrowed host type. No generated
        // declaration may shadow that type (or vice versa), even on a continuation.
        let mut names = BTreeMap::new();
        if profile.is_some() {
            for name in ["BoundGuard", "BoundCause", "BoundInput"] {
                names.insert(name.into(), false);
            }
        }
        let mut outputs = BTreeSet::new();
        let mut decls = Vec::new();
        let mut indexes = Vec::new();
        for group in calls.chunk_by(|_, next| matches!(next.name.as_str(), "members" | "by")) {
            let head = &group[0];
            let error = |why: &str| located(head, why);
            if decls.len() + indexes.len() == 16 {
                return Err(error("at most 16 declarations"));
            }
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
            if head.name == "index" {
                if indexes.is_empty() {
                    reserve("BoundIndexes".into(), false, head)?;
                    reserve("BoundSlot".into(), false, head)?;
                }
                indexes.push(index::Index::parse(group, &decls, |name, host| {
                    reserve(name, host, head)
                })?);
                continue;
            }
            let mut d = Declaration::parse(head).map_err(error)?;
            reserve(d.ty.clone(), d.mode == "host", head)?;
            if d.kind == "counters" {
                reserve(rust::pascal(d.keys[0]), false, head)?;
            }
            if d.keys.iter().any(|k| !outputs.insert(*k)) {
                return Err(error("duplicate binding output"));
            }
            let mut start = 0;
            for call in group {
                if call.name == "by" {
                    return Err(located(call, "by requires a preceding slot index"));
                }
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
            if d.kind == "binding" && (d.members[0].0 != "keep" || !d.accepts("replace")) {
                return Err(error("binding requires keep first and replace"));
            }
            decls.push(d);
        }
        let schema = Self {
            declarations: decls,
            indexes,
            profile,
        };
        let error = |msg: &str| SyntaxError::InvalidValue(msg.into()).at_line(line);
        let Some(events) = schema
            .kind("events")
            .filter(|_| schema.kind("states").is_some())
        else {
            return Err(error("expected events and states declarations"));
        };
        if let Some(p) = profile {
            if p.summary == p.finish || !events.accepts(p.summary) || !events.accepts(p.finish) {
                return Err(error(
                    "expected distinct declared summary and finish events",
                ));
            }
            if p.cause.is_some()
                && !schema
                    .cause()
                    .is_some_and(|d| d.kind == "effect" && d.mode == "default")
            {
                return Err(error("expected a defaulted cause effect"));
            }
        }
        Ok(schema)
    }

    fn cause(&self) -> Option<&Declaration<'a>> {
        self.output(self.profile?.cause?)
    }

    fn kind(&self, kind: &str) -> Option<&Declaration<'a>> {
        self.declarations.iter().find(|d| d.kind == kind)
    }

    fn output(&self, key: &str) -> Option<&Declaration<'a>> {
        self.declarations.iter().find(|d| d.keys.contains(&key))
    }

    pub(super) fn check(&self, row: &Transition<'a>) -> Result<Vec<Guard<'a>>, &'static str> {
        if !self.kind("events").is_some_and(|d| d.accepts(row.event)) {
            return Err("undeclared event");
        }
        for (key, value) in &row.outputs {
            let binding = self.output(key).ok_or("undeclared output")?;
            if binding.mode == "host" {
                ident(value)?;
            }
            if !binding.accepts(value) {
                return Err("undeclared output value or host-owned field");
            }
        }
        let profile = self.profile;
        if let Some(p) = profile {
            if row.value.as_ref().is_some_and(|r| *r.end() > p.max_value) {
                return Err("numeric selector out of range");
            }
            if row.event == p.summary
                && (row.guards.len() > 1
                    || row.guards.iter().any(|s| !s.starts_with("state."))
                    || row.outputs.contains_key("next"))
            {
                return Err("a summary only reads state and an optional number");
            }
        }

        let mut guards = Vec::new();
        for &key in &row.guards {
            let guard = match key.split_once('.') {
                Some((kind @ ("state" | "unless"), value)) => {
                    if !self.kind("states").is_some_and(|d| d.accepts(value)) {
                        return Err("undeclared state");
                    }
                    if kind == "state" {
                        Guard::State(value)
                    } else {
                        Guard::Unless(value)
                    }
                }
                // The row API leaves host-specific qualifiers and input modes to its binder.
                Some(_) if profile.is_none() => continue,
                Some(("cause", value)) => {
                    if !profile.is_some_and(|p| p.finish == row.event)
                        || !self.cause().is_some_and(|d| d.accepts(value))
                    {
                        return Err("expected a declared cause on the finish event");
                    }
                    Guard::Cause(value)
                }
                Some(_) => return Err("unknown transition guard qualifier"),
                None => match key {
                    "command" if profile.is_none() || row.is_command() && row.value.is_none() => {
                        continue;
                    }
                    "command" => return Err("command boundaries cannot be conditional"),
                    "missing" if profile.is_some() && row.value.is_some() => {
                        return Err("missing value cannot match a numeric selector");
                    }
                    "missing" => Guard::Missing,
                    "orphan" => Guard::Orphan,
                    "gap" => Guard::Gap,
                    _ => {
                        let facts = self.kind("facts").ok_or("undeclared fact")?;
                        if facts.accepts(key) {
                            Guard::Fact(key)
                        } else if let Some(&(ty, "host")) = facts.members.last() {
                            if profile.is_some() {
                                ident(key)?;
                            }
                            Guard::HostFact(ty, key)
                        } else {
                            return Err("undeclared fact");
                        }
                    }
                },
            };
            if profile.is_some() {
                guards.push(guard);
            }
        }
        Ok(guards)
    }
}
