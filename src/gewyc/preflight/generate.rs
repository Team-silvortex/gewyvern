//! Project a valid draft to a self-contained program, then compile it back.
use super::{CompilerFinding, Draft, Observation, RenderFormat, gewyc_surface_json, parse_draft};
use crate::dsl;
use crate::gewyc::binding_report;
use crate::template::{FragmentParamValue, TemplateBinding};
use gewylang_contract::{GEWYLANG_LANGUAGE_ID, GEWYLANG_SYNTAX_VERSION};
use gewylang_syntax::is_pipeline_identifier;
use serde_json::json;

/// Return source only after the real compiler produces the exact preflight binding.
/// No suggested repair is applied and no file or package is read.
pub fn render_generated_source(
    input: &str,
    template: Option<&str>,
    format: RenderFormat,
) -> Result<String, String> {
    let draft = parse_draft(input)?;
    let id = template_id(&draft, template)?;
    let (report, expected) = draft.analyze(&id, None);
    if let Some(first) = report.findings.first() {
        return Err(format!(
            "draft failed preflight: {} {}: {} {} Run gewyc preflight with --json for all findings.",
            first.code, first.path, first.message, first.suggestion
        ));
    }
    let source = emit(&draft, &expected)?;
    verify(&source, &expected)?;
    Ok(match format {
        RenderFormat::Text => source,
        RenderFormat::Json => {
            let fingerprint = binding_report(&expected).fingerprint();
            gewyc_surface_json(
                "generate",
                json!({
                    "language": GEWYLANG_LANGUAGE_ID, "syntax_version": GEWYLANG_SYNTAX_VERSION,
                    "compiler_version": env!("CARGO_PKG_VERSION"), "template_id": id,
                    "source": source,
                    "roundtrip": {
                        "binding_equal": true,
                        "binding_fingerprint": {
                            "algorithm": fingerprint.algorithm(),
                            "encoding_version": fingerprint.encoding_version(),
                            "digest": fingerprint.digest_hex(),
                        }
                    },
                })
                .to_string(),
            )
        }
    })
}

fn template_id(draft: &Draft, requested: Option<&str>) -> Result<String, String> {
    let valid = |name: &str| {
        name.len() <= 128
            && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && name.split('_').all(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
    };
    if let Some(id) = requested {
        if !valid(id) {
            return Err("--template expects a bare lower_snake_case name starting with a letter (up to 128 bytes)".into());
        }
        return Ok(id.to_owned());
    }
    let operation = draft.operation.as_deref().unwrap_or("draft");
    let stem = operation.strip_suffix("_path").unwrap_or(operation);
    let id = format!("{stem}_path");
    Ok(if valid(&id) { id } else { "draft_path".into() })
}

fn emit(draft: &Draft, binding: &TemplateBinding) -> Result<String, String> {
    let template = &binding.template;
    let id = &template.id;
    let unit = format!("{}_rules", id.strip_suffix("_path").unwrap_or(id));
    let window = template
        .window_profile
        .as_ref()
        .ok_or("missing draft window")?;
    let mut lines = vec![format!("fn {unit}() =")];
    for fragment in &template.fragment_set {
        lines.push(format!("  |> fragment :{fragment}"));
    }
    lines.push(format!(
        "  |> operation :{}",
        draft.operation.as_deref().unwrap_or("unknown")
    ));
    for (i, step) in draft.steps.iter().enumerate() {
        let call = step.call(i)?;
        lines.push(format!("  |> {} {}", call.name, call.args.join(", ")));
    }
    lines.push(format!("  |> program_model :{id}_model"));
    lines.push(format!("  |> reason_model :{id}_reason"));
    for obs in &draft.observations {
        lines.push(observe(obs));
    }
    lines.push(String::new());
    lines.push(format!("template :{id}"));
    lines.push(format!(
        "|> window(duration_ms: {}, lateness_ms: {})",
        window.duration_ms, window.lateness_ms
    ));
    lines.push(format!("|> use :{unit}"));
    for (fragment, params) in &binding.fragment_params {
        for (key, param) in params {
            let value = match param {
                FragmentParamValue::String(s) => json!(s).to_string(),
                FragmentParamValue::Bool(b) => b.to_string(),
                FragmentParamValue::U64(n) => n.to_string(),
            };
            lines.push(format!("|> param :{fragment}.{key}, {value}"));
        }
    }
    lines.push(String::new());
    Ok(lines.join("\n"))
}

fn observe(obs: &Observation) -> String {
    let pred = if is_pipeline_identifier(&obs.pred) {
        format!(":{}", obs.pred)
    } else {
        json!(obs.pred).to_string()
    };
    let stage = obs.stage.as_deref().unwrap_or("none");
    let event = obs.event.as_deref().unwrap_or("none");
    let name = obs.narr.as_deref().unwrap_or("none");
    let narr = if dsl::BUILTIN_NARRATIVES.iter().any(|(id, _)| *id == name) {
        format!(":{name}")
    } else {
        let text = name.strip_prefix("static:").unwrap_or(name);
        json!(format!("static:{text}")).to_string()
    };
    let mut line = format!(
        "  |> observe pred: {pred}, stage: :{stage}, event: :{event}, narr: {narr}, dedupe: {}",
        obs.dedupe
    );
    if let Some(module) = &obs.module {
        line.push_str(&format!(", mod: :{module}"));
    }
    if let Some(phase) = &obs.phase {
        line.push_str(&format!(", phase: :{phase}"));
    }
    line
}

pub(super) fn verify(source: &str, expected: &TemplateBinding) -> Result<(), String> {
    let compiled = dsl::compile_str(source).map_err(|err| {
        let f = CompilerFinding::from(&err);
        let location = f
            .line
            .map(|line| format!(" at line {line}"))
            .unwrap_or_default();
        format!(
            "generated source failed to compile{location}: {}: {}",
            f.code, f.message
        )
    })?;
    if &compiled != expected {
        return Err("generated source changed the draft binding; refusing to emit it".into());
    }
    Ok(())
}
