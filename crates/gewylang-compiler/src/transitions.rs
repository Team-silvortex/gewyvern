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
    visit(&parse_str(source)?, template, |row| bind(&mut table, row))?;
    Ok(table)
}

/// Compile a closed profile to Serde types and pre-lowered Rust rule rows.
/// The caller owns file selection and publication. No Rust expressions, paths
/// or code fragments are accepted from the template.
pub fn compile_transition_bindings(source: &str, template: &str) -> Result<String, SyntaxError> {
    let module = parse_str(source)?;
    let mut rows = Vec::new();
    let bindings = visit(&module, template, |row| {
        rows.push(row);
        Ok(())
    })?
    .ok_or(SyntaxError::MissingField("events and states declarations"))?;
    Ok(bindings.emit(&rows))
}

fn visit<'a>(
    module: &'a PipelineModule,
    template: &str,
    mut bind: impl FnMut(Transition<'a>) -> Result<(), &'static str>,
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
        .then(|| Bindings::parse(declarations, head.line_no))
        .transpose()?;
    for call in rules {
        lower(call)
            .and_then(|row| {
                if let Some(schema) = &schema {
                    schema.check(&row)?;
                }
                bind(row)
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
