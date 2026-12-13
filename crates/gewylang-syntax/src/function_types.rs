use super::{
    PipelineCall, PipelineLetBinding, PipelineParam, PipelineValueKind, SyntaxError as DslError,
    diagnostics::{
        pipeline_declared_kind_conflict_message, pipeline_inferred_kind_conflict_message,
    },
};
use std::collections::{BTreeMap, BTreeSet};

pub fn pipeline_value_kind_text(kind: PipelineValueKind) -> &'static str {
    match kind {
        PipelineValueKind::Atom => "atom",
        PipelineValueKind::Bool => "bool",
        PipelineValueKind::U64 => "u64",
        PipelineValueKind::Predicate => "predicate",
        PipelineValueKind::Narrative => "narrative",
        PipelineValueKind::Stage => "stage",
        PipelineValueKind::KeyEvent => "key_event",
        PipelineValueKind::Phase => "phase",
    }
}

pub(super) fn format_pipeline_param_signature(param: &PipelineParam) -> String {
    let mut rendered = param.name.clone();
    if let Some(kind) = param.declared_kind {
        rendered.push_str(": ");
        rendered.push_str(pipeline_value_kind_text(kind));
    }
    if let Some(default) = &param.default_value {
        rendered.push_str(" = ");
        rendered.push_str(default);
    }
    rendered
}

pub fn format_pipeline_function_signature(function_name: &str, params: &[PipelineParam]) -> String {
    let params = params
        .iter()
        .map(format_pipeline_param_signature)
        .collect::<Vec<_>>()
        .join(", ");
    format!("{function_name}({params})")
}

impl PipelineValueKind {
    pub const ALL: &'static [Self] = &[
        Self::Atom,
        Self::Bool,
        Self::U64,
        Self::Predicate,
        Self::Narrative,
        Self::Stage,
        Self::KeyEvent,
        Self::Phase,
    ];
}

pub(super) fn parse_pipeline_value_kind_name(value: &str) -> Result<PipelineValueKind, DslError> {
    let name = value.trim();
    PipelineValueKind::ALL
        .iter()
        .copied()
        .find(|&kind| pipeline_value_kind_text(kind) == name)
        .ok_or_else(|| {
            let names = PipelineValueKind::ALL
                .iter()
                .copied()
                .map(pipeline_value_kind_text)
                .collect::<Vec<_>>();
            DslError::InvalidValue(format!(
                "unknown pipeline parameter kind '{name}'. Expected one of: {}",
                names.join(", ")
            ))
        })
}

pub(super) fn resolve_pipeline_param_kind(
    function_signature: &str,
    param_name: &str,
    declared_kind: Option<PipelineValueKind>,
    inferred_kind: Option<PipelineValueKind>,
) -> Result<Option<PipelineValueKind>, DslError> {
    match (declared_kind, inferred_kind) {
        (Some(declared), Some(inferred)) if declared != inferred => Err(DslError::InvalidValue(
            pipeline_declared_kind_conflict_message(
                function_signature,
                param_name,
                pipeline_value_kind_text(declared),
                pipeline_value_kind_text(inferred),
            ),
        )),
        (Some(declared), _) => Ok(Some(declared)),
        (None, inferred) => Ok(inferred),
    }
}

pub(super) fn infer_pipeline_param_kinds(
    function_signature: &str,
    params: &[PipelineParam],
    local_bindings: &[PipelineLetBinding],
    body: &[PipelineCall],
) -> Result<BTreeMap<String, PipelineValueKind>, DslError> {
    let param_names = params
        .iter()
        .map(|param| param.name.clone())
        .collect::<BTreeSet<_>>();
    let local_binding_names = local_bindings
        .iter()
        .map(|binding| binding.name.clone())
        .collect::<BTreeSet<_>>();
    let mut requirements = BTreeMap::<String, PipelineValueKind>::new();

    for call in body {
        infer_call_placeholder_kinds(function_signature, call, &mut requirements)?;
    }

    let mut changed = true;
    while changed {
        changed = false;
        for binding in local_bindings {
            let Some(kind) = requirements.get(&binding.name).copied() else {
                continue;
            };
            visit_placeholders(&binding.value, |placeholder| {
                if !param_names.contains(placeholder) && !local_binding_names.contains(placeholder)
                {
                    return Ok(());
                }
                if note_requirement(function_signature, &mut requirements, placeholder, kind)? {
                    changed = true;
                }
                Ok(())
            })?;
        }
    }

    Ok(requirements
        .into_iter()
        .filter(|(name, _)| param_names.contains(name))
        .collect())
}

fn infer_call_placeholder_kinds(
    function_signature: &str,
    call: &PipelineCall,
    output: &mut BTreeMap<String, PipelineValueKind>,
) -> Result<(), DslError> {
    match call.name.as_str() {
        "template" | "fragment" | "operation" | "program_model" => {
            if let Some(arg) = call.args.first() {
                note_placeholders(function_signature, output, arg, PipelineValueKind::Atom)?;
            }
        }
        "window" => {
            if call.args.len() == 1 && !looks_like_keyword_arg(&call.args[0]) {
                note_placeholders(
                    function_signature,
                    output,
                    &call.args[0],
                    PipelineValueKind::Atom,
                )?;
            } else {
                for arg in &call.args {
                    if let Some(("duration_ms" | "lateness_ms", value)) = split_keyword_arg(arg) {
                        note_placeholders(
                            function_signature,
                            output,
                            value,
                            PipelineValueKind::U64,
                        )?;
                    }
                }
            }
        }
        "evidence" => {
            if let Some(arg) = call.args.first() {
                note_placeholders(function_signature, output, arg, PipelineValueKind::Atom)?;
            }
            if let Some(arg) = call.args.get(1) {
                note_placeholders(function_signature, output, arg, PipelineValueKind::Atom)?;
            }
        }
        "reply" | "follow" | "assert" => {
            for arg in &call.args {
                let (value, kind) = match split_keyword_arg(arg) {
                    Some(("timeout_ms", value)) if call.name != "assert" => {
                        (value, PipelineValueKind::U64)
                    }
                    Some(("total_ms" | "wait_ms" | "gap_ms", value)) if call.name == "assert" => {
                        (value, PipelineValueKind::U64)
                    }
                    Some(("max_rounds", value)) if call.name == "follow" => {
                        (value, PipelineValueKind::U64)
                    }
                    _ => (arg.as_str(), PipelineValueKind::Atom),
                };
                note_placeholders(function_signature, output, value, kind)?;
            }
        }
        "partition" | "key" => {
            for arg in &call.args {
                note_placeholders(function_signature, output, arg, PipelineValueKind::Atom)?;
            }
        }
        "bind" | "compare" => {
            for (index, arg) in call.args.iter().enumerate() {
                let kind = if index == 0 {
                    PipelineValueKind::Phase
                } else {
                    PipelineValueKind::Atom
                };
                note_placeholders(function_signature, output, arg, kind)?;
            }
        }
        "repeat" => {
            for arg in &call.args {
                match split_keyword_arg(arg) {
                    Some(("min" | "max", value)) => note_placeholders(
                        function_signature,
                        output,
                        value,
                        PipelineValueKind::U64,
                    )?,
                    _ => note_placeholders(
                        function_signature,
                        output,
                        arg,
                        PipelineValueKind::Phase,
                    )?,
                }
            }
        }
        "timing" => {
            for arg in &call.args {
                if let Some(("timeout_ms", value)) = split_keyword_arg(arg) {
                    note_placeholders(function_signature, output, value, PipelineValueKind::U64)?;
                }
            }
        }
        "transaction" => {
            for arg in &call.args {
                let value = match split_keyword_arg(arg) {
                    Some(("overflow", value)) => value,
                    _ => arg,
                };
                note_placeholders(function_signature, output, value, PipelineValueKind::Atom)?;
            }
        }
        "sequence" | "branch" | "when" | "optional" => {
            for (index, arg) in call.args.iter().enumerate() {
                let kind = if index == 0 && call.name != "optional" {
                    PipelineValueKind::Atom
                } else {
                    PipelineValueKind::Phase
                };
                note_placeholders(function_signature, output, arg, kind)?;
            }
        }
        "program_rule" | "reason_rule" | "observe" => {
            let positional = pipeline_rule_positionals(&call.name);
            for (index, arg) in call.args.iter().enumerate() {
                let (name, value) = if let Some(pair) = split_keyword_arg(arg) {
                    pair
                } else if let Some(&field) = positional.get(index) {
                    (field, arg.as_str())
                } else {
                    continue;
                };
                if let Some((_, kind)) = pipeline_rule_field(&call.name, name) {
                    note_placeholders(function_signature, output, value, kind)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Legacy shorthand is defined only for single-output rules.
pub fn pipeline_rule_positionals(step: &str) -> &'static [&'static str] {
    match step {
        "program_rule" => &["predicate", "stage", "narrative", "dedupe"],
        "reason_rule" => &["predicate", "key_event", "narrative", "dedupe"],
        _ => &[],
    }
}

/// Return the same canonical name and parameter kind for inference and lowering.
pub fn pipeline_rule_field(step: &str, name: &str) -> Option<(&'static str, PipelineValueKind)> {
    use PipelineValueKind::*;
    if !matches!(step, "program_rule" | "reason_rule" | "observe") {
        return None;
    }
    Some(match name {
        "predicate" | "pred" => ("predicate", Predicate),
        "stage" if step != "reason_rule" => ("stage", Stage),
        "key_event" | "event" if step != "program_rule" => ("key_event", KeyEvent),
        "narrative" | "narr" => ("narrative", Narrative),
        "dedupe" => ("dedupe", Bool),
        "module" | "mod" => ("module", Atom),
        "phase" => ("phase", Phase),
        _ => return None,
    })
}

fn note_placeholders(
    function_signature: &str,
    output: &mut BTreeMap<String, PipelineValueKind>,
    value: &str,
    kind: PipelineValueKind,
) -> Result<(), DslError> {
    if !value.as_bytes().contains(&b'$') {
        return Ok(());
    }
    visit_placeholders(value, |placeholder| {
        note_requirement(function_signature, output, placeholder, kind).map(|_| ())
    })
}

fn note_requirement(
    function_signature: &str,
    output: &mut BTreeMap<String, PipelineValueKind>,
    name: &str,
    kind: PipelineValueKind,
) -> Result<bool, DslError> {
    match output.get(name).copied() {
        Some(existing) if existing == kind => Ok(false),
        Some(existing) => Err(DslError::InvalidValue(
            pipeline_inferred_kind_conflict_message(
                function_signature,
                name,
                pipeline_value_kind_text(existing),
                pipeline_value_kind_text(kind),
            ),
        )),
        None => {
            output.insert(name.to_string(), kind);
            Ok(true)
        }
    }
}

fn visit_placeholders(
    value: &str,
    mut visit: impl FnMut(&str) -> Result<(), DslError>,
) -> Result<(), DslError> {
    let bytes = value.as_bytes();
    let mut index = 0usize;

    while index < bytes.len() {
        let Some(offset) = bytes[index..].iter().position(|byte| *byte == b'$') else {
            return Ok(());
        };
        index += offset;
        let next = index + 1;
        let Some(&next_byte) = bytes.get(next) else {
            return Ok(());
        };

        if next_byte == b'{' {
            let name_start = next + 1;
            let Some(close_offset) = bytes[name_start..].iter().position(|byte| *byte == b'}')
            else {
                return Ok(());
            };
            let name_end = name_start + close_offset;
            let name = value[name_start..name_end].trim();
            if !name.is_empty() {
                visit(name)?;
            }
            index = name_end + 1;
            continue;
        }

        if is_pipeline_placeholder_byte(next_byte) {
            let mut end = next + 1;
            while end < bytes.len() && is_pipeline_placeholder_byte(bytes[end]) {
                end += 1;
            }
            visit(&value[next..end])?;
            index = end;
            continue;
        }

        index += 1;
    }
    Ok(())
}

fn is_pipeline_placeholder_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

fn split_keyword_arg(arg: &str) -> Option<(&str, &str)> {
    let trimmed = arg.trim();
    if trimmed.starts_with(':') || trimmed.starts_with('"') {
        return None;
    }
    let (name, value) = trimmed.split_once(':')?;
    let name = name.trim();
    let value = value.trim();
    if name.is_empty() || value.is_empty() {
        return None;
    }
    Some((name, value))
}

fn looks_like_keyword_arg(arg: &str) -> bool {
    split_keyword_arg(arg).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(value: &str) -> Vec<String> {
        let mut output = Vec::new();
        visit_placeholders(value, |placeholder| {
            output.push(placeholder.to_string());
            Ok(())
        })
        .unwrap();
        output
    }

    #[test]
    fn placeholder_visitor_preserves_supported_forms_and_unicode_boundaries() {
        assert_eq!(
            placeholders("前缀 $first ${ second } $third-tail $9 $é"),
            ["first", "second", "third-tail", "9"]
        );
    }

    #[test]
    fn unclosed_braced_placeholder_stops_inference_like_the_original_scanner() {
        assert!(placeholders("${broken $later").is_empty());
    }
}
