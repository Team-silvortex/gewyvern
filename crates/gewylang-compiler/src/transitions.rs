//! A bounded, flat GewyLang host profile for already decoded events.
//! This is deliberately separate from live observation bindings.
mod bindings;

use bindings::Bindings;
use gewylang_syntax::{
    PipelineCall, PipelineModule, SyntaxError, is_pipeline_identifier, parse_str,
};
use std::collections::BTreeMap;
use std::ops::RangeInclusive;

/// One ordered rule. The host binds names to typed inputs and outputs once.
pub struct Transition<'a> {
    pub event: &'a str,
    pub value: Option<RangeInclusive<u64>>,
    pub guards: Vec<&'a str>,
    pub outputs: BTreeMap<&'a str, &'a str>,
}

/// Compile a self-contained template. No file resolution, function expansion,
/// actions or clocks. Never publish a partially bound table on a bad row.
pub fn compile_transitions<T>(
    source: &str,
    template: &str,
    mut table: T,
    mut bind: impl FnMut(&mut T, Transition<'_>) -> Result<(), &'static str>,
) -> Result<T, SyntaxError> {
    visit(&parse_str(source)?, template, None, |row, _| {
        bind(&mut table, row)
    })?;
    Ok(table)
}

/// Compile a closed profile to Serde types and pre-lowered Rust rule rows.
/// The caller owns file selection and publication. No Rust expressions, paths
/// or code fragments are accepted from the template.
pub fn compile_transition_bindings(source: &str, template: &str) -> Result<String, SyntaxError> {
    generate(source, template, None)
}

/// Roles in the host's existing vocabulary, never Rust paths or expressions.
#[derive(Clone, Copy)]
pub struct TransitionProfile<'a> {
    /// A read-only event restricted to a number and at most one positive state guard.
    pub summary: &'a str,
    /// The only event allowed to inspect the cause.
    pub finish: &'a str,
    /// Key of a defaulted effect; None disables cause guards.
    pub cause: Option<&'a str>,
    /// Upper bound (inclusive) for numeric selectors in this profile.
    pub max_value: u64,
}

/// Compile a closed template to ordered Rust dispatch and typed projections.
/// The generated module depends on Serde and `gewylang-ir`, not this compiler.
pub fn compile_transition_program(
    source: &str,
    template: &str,
    profile: TransitionProfile<'_>,
) -> Result<String, SyntaxError> {
    generate(source, template, Some(profile))
}

type BoundRow<'a> = (Transition<'a>, Vec<bindings::Guard<'a>>);

fn generate(
    source: &str,
    template: &str,
    profile: Option<TransitionProfile<'_>>,
) -> Result<String, SyntaxError> {
    let module = parse_str(source)?;
    let mut rows = Vec::new();
    let bindings = visit(&module, template, profile, |row, guards| {
        if profile.is_some() && row.shadowed(&rows) {
            return Err(if row.is_command() {
                "duplicate command boundary"
            } else {
                "transition shadowed by an earlier rule"
            });
        }
        rows.push((row, guards));
        Ok(())
    })?
    .ok_or(SyntaxError::MissingField("events and states declarations"))?;
    Ok(bindings.emit(&rows))
}

impl Transition<'_> {
    fn is_command(&self) -> bool {
        self.guards == ["command"]
    }

    // Several earlier ranges may jointly make a later match arm unreachable.
    // A numbered row, even 0..=u64::MAX, cannot cover an absent observation.
    fn shadowed(&self, rows: &[BoundRow<'_>]) -> bool {
        let mut intervals = Vec::new();
        for (prior, _) in rows {
            if self.event != prior.event
                || self.is_command() != prior.is_command()
                || !prior.guards.iter().all(|g| self.guards.contains(g))
            {
                continue;
            }
            let Some(range) = &prior.value else {
                return true;
            };
            intervals.push((*range.start(), *range.end()));
        }
        let Some(target) = &self.value else {
            return false;
        };
        intervals.sort_unstable();
        let mut pending = *target.start();
        for (lo, hi) in intervals {
            if lo > pending {
                break;
            }
            if hi >= *target.end() {
                return true;
            }
            pending = pending.max(hi + 1);
        }
        false
    }
}

fn visit<'a>(
    module: &'a PipelineModule,
    template: &str,
    profile: Option<TransitionProfile<'a>>,
    mut bind: impl FnMut(Transition<'a>, Vec<bindings::Guard<'a>>) -> Result<(), &'static str>,
) -> Result<Option<Bindings<'a>>, SyntaxError> {
    let head = module
        .template
        .as_ref()
        .ok_or(SyntaxError::MissingField("template"))?;
    let start = module
        .body
        .iter()
        .position(|c| c.name == "on")
        .unwrap_or(module.body.len());
    let (declarations, rules) = module.body.split_at(start);
    if !matches!(head.args.as_slice(), [name] if atom(name) == Ok(template))
        || !module.functions.is_empty()
        || !(1..=128).contains(&rules.len())
        || declarations.len() > 64
    {
        return Err(SyntaxError::InvalidValue(format!(
            "expected template :{template}, at most 64 declaration lines and 1..128 on rules"
        ))
        .at_line(head.line_no));
    }
    let schema = (!declarations.is_empty())
        .then(|| Bindings::parse(declarations, head.line_no, profile))
        .transpose()?;
    for call in rules {
        lower(call)
            .and_then(|row| {
                let guards = match &schema {
                    Some(schema) => schema.check(&row)?,
                    None => Vec::new(),
                };
                bind(row, guards)
            })
            .map_err(|why| {
                SyntaxError::InvalidValue(why.into())
                    .at_line_column(call.line_no, Some(call.column_no))
            })?;
    }
    Ok(schema)
}

fn atom(raw: &str) -> Result<&str, &'static str> {
    raw.strip_prefix(':')
        .filter(|v| is_pipeline_identifier(v))
        .ok_or("expected an atom")
}

fn lower(call: &PipelineCall) -> Result<Transition<'_>, &'static str> {
    if call.name != "on" || !(2..=16).contains(&call.args.len()) {
        return Err("expected on with an event, optional range and guards, and named outputs");
    }
    let event = atom(&call.args[0])?;
    let mut bounds = Vec::new();
    let mut guards = Vec::new();
    let mut outputs = BTreeMap::new();
    for arg in &call.args[1..] {
        if arg.starts_with(':') && outputs.is_empty() {
            let guard = &arg[1..];
            if !guard.split('.').all(is_pipeline_identifier) {
                return Err("invalid transition guard");
            }
            if guards.contains(&guard) {
                return Err("duplicate transition guard");
            }
            guards.push(guard);
        } else if let Some((key, value)) = arg.split_once(':') {
            let key = key.trim();
            if !is_pipeline_identifier(key) || outputs.insert(key, atom(value.trim())?).is_some() {
                return Err("invalid or duplicate transition output");
            }
        } else {
            if !guards.is_empty() || !outputs.is_empty() {
                return Err("a numeric selector must precede guards and outputs");
            }
            if !arg.bytes().all(|b| b.is_ascii_digit()) {
                return Err("expected an unsigned selector");
            }
            bounds.push(
                arg.parse::<u64>()
                    .map_err(|_| "expected an unsigned selector")?,
            );
        }
    }
    if outputs.is_empty() {
        return Err("missing transition outputs");
    }
    let value = match bounds.as_slice() {
        [] => None,
        [n] => Some(*n..=*n),
        [lo, hi] if lo <= hi => Some(*lo..=*hi),
        _ => return Err("expected an inclusive ascending range"),
    };
    Ok(Transition {
        event,
        value,
        guards,
        outputs,
    })
}
