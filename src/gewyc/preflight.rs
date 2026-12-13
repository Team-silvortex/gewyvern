//! Validate an observation plan, with optional guarded repairs or verified source generation.
mod evidence;
mod generate;
mod repair;
mod steps;
#[cfg(test)]
mod tests;

use super::{CompilerFinding, RenderFormat, render::gewyc_surface_json};
use crate::dsl;
use crate::ir::RuleTemplate;
use crate::program::ProgramModel;
use crate::reason::{ReasonModel, ReasonProfile};
use crate::template::{Template, TemplateBinding, default_5s_window};
use gewylang_contract::{GEWYLANG_LANGUAGE_ID, GEWYLANG_SYNTAX_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const MAX_PREFLIGHT_BYTES: usize = 64 * 1024;
pub use generate::render_generated_source;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    #[serde(default)]
    operation: Option<String>,
    #[serde(default)]
    window_ms: Option<u64>,
    #[serde(default)]
    fragments: Vec<String>,
    #[serde(default, deserialize_with = "unique_fields")]
    parameters: BTreeMap<String, Value>,
    #[serde(default)]
    observations: Vec<Observation>,
    #[serde(default)]
    steps: Vec<steps::Step>,
}

// A repeated timeout or sampling option must not silently change the plan.
fn unique_fields<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, Value>, D::Error> {
    struct Fields;
    impl<'de> serde::de::Visitor<'de> for Fields {
        type Value = BTreeMap<String, Value>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an object with unique keys")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            let mut fields = BTreeMap::new();
            while let Some((name, value)) = map.next_entry()? {
                if fields.insert(name, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate preflight field"));
                }
            }
            Ok(fields)
        }
    }
    deserializer.deserialize_map(Fields)
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Observation {
    pred: String,
    stage: Option<String>,
    event: Option<String>,
    narr: Option<String>,
    dedupe: bool,
    #[serde(rename = "mod")]
    module: Option<String>,
    phase: Option<String>,
}

#[derive(Serialize, PartialEq)]
struct Finding {
    code: &'static str,
    path: String,
    message: String,
    suggestion: &'static str,
    #[serde(skip_serializing_if = "Value::is_null")]
    details: Value,
}

#[derive(Default)]
struct Report {
    findings: Vec<Finding>,
    effective_key: Option<Vec<String>>,
    candidate: Option<repair::Candidate>,
}

impl Report {
    fn issue(
        &mut self,
        code: &'static str,
        path: impl Into<String>,
        message: impl Into<String>,
        suggestion: &'static str,
        details: Value,
    ) {
        self.findings.push(Finding {
            code,
            path: path.into(),
            message: message.into(),
            suggestion,
            details,
        });
    }

    fn render(self, format: RenderFormat) -> String {
        let valid = self.findings.is_empty();
        match format {
            RenderFormat::Json => {
                let mut payload = json!({
                    "language": GEWYLANG_LANGUAGE_ID, "syntax_version": GEWYLANG_SYNTAX_VERSION,
                    "compiler_version": env!("CARGO_PKG_VERSION"),
                    "valid": valid, "finding_count":self.findings.len(), "findings":self.findings,
                    "effective_key": self.effective_key,
                });
                if let Some(candidate) = self.candidate {
                    payload["repair"] = candidate.finish(&self.findings);
                }
                gewyc_surface_json("preflight", payload.to_string())
            }
            RenderFormat::Text => {
                let mut lines = vec![format!(
                    "preflight: {}",
                    if valid { "valid" } else { "invalid" }
                )];
                for f in &self.findings {
                    lines.push(format!(
                        "{} {}: {} {}",
                        f.code, f.path, f.message, f.suggestion
                    ));
                    if !f.details.is_null() {
                        lines.push(format!("  {}", f.details));
                    }
                }
                lines.join("\n")
            }
        }
    }
}

/// A well-formed draft always produces a report, including on semantic failure.
pub fn render_preflight(input: &str, format: RenderFormat) -> Result<String, String> {
    Ok(parse_draft(input)?.check(None).render(format))
}

/// JSON only. The opt-in patch guards against stale edits by including the
/// original draft in a root test. Never use this report as a redacted log.
pub fn render_preflight_with_patch(input: &str) -> Result<String, String> {
    let draft = parse_draft(input)?;
    // Keep absent fields distinct from defaults. Decode the typed draft first
    // so a duplicate field cannot disappear into a JSON map.
    let original =
        serde_json::from_str(input).map_err(|e| format!("invalid preflight draft: {e}"))?;
    Ok(draft
        .check(Some(repair::Candidate::new(original)))
        .render(RenderFormat::Json))
}

fn parse_draft(input: &str) -> Result<Draft, String> {
    if input.len() > MAX_PREFLIGHT_BYTES {
        return Err(format!(
            "preflight input exceeds {MAX_PREFLIGHT_BYTES} bytes"
        ));
    }
    if !input.trim_start().starts_with('{') {
        return Err("expected a JSON object for the preflight draft".into());
    }
    let draft: Draft =
        serde_json::from_str(input).map_err(|e| format!("invalid preflight draft: {e}"))?;
    if draft.observations.len() > 128
        || draft.steps.len() > 128
        || draft.fragments.len() > 32
        || draft.parameters.len() > 32
    {
        return Err(
            "preflight accepts up to 128 observations, 128 steps, 32 fragments and 32 parameters"
                .into(),
        );
    }
    Ok(draft)
}

impl Draft {
    fn check(&self, candidate: Option<repair::Candidate>) -> Report {
        self.analyze("preflight", candidate).0
    }

    fn analyze(&self, id: &str, candidate: Option<repair::Candidate>) -> (Report, TemplateBinding) {
        let mut report = Report {
            candidate,
            ..Report::default()
        };
        let mut window = default_5s_window();
        window.id = "inline".into();
        if let Some(ms) = self.window_ms {
            window.duration_ms = ms;
            if !window.accepts_timeout(ms) {
                report.issue(
                    "invalid_window",
                    "/window_ms",
                    "Invalid observation window.",
                    "Use a positive signed 64-bit millisecond duration.",
                    Value::Null,
                );
            }
        }
        if self.observations.is_empty() {
            report.issue(
                "missing_observation",
                "/observations",
                "No observations.",
                "Add at least one observation with a pred from catalog predicates.",
                Value::Null,
            );
        }
        let mut model = ProgramModel {
            id: format!("{id}_model"),
            operation: dsl::parse_operation(self.operation.as_deref().unwrap_or("unknown")),
            rules: Vec::new(),
            completion: None,
            timeout_ms: None,
        };
        let mut reason = ReasonModel {
            id: format!("{id}_reason"),
            rules: Vec::new(),
        };
        // Preserve JSON indices when a bad predicate cannot produce a rule.
        let mut indices = Vec::new();
        for (i, obs) in self.observations.iter().enumerate() {
            if let Some((rule, event)) = obs.rules(i, &mut report) {
                indices.push(i);
                model.rules.push(rule);
                reason.rules.push(event);
            }
        }
        steps::check(self, &mut model, &window, &indices, &mut report);
        let mut binding = Template {
            id: id.into(),
            fragment_set: Vec::new(),
            window_profile: Some(window),
            program_model: Some(model),
            reason_profile: Some(ReasonProfile::Declarative(reason)),
        }
        .bind();
        evidence::check(self, &mut binding, &indices, &mut report);
        (report, binding)
    }
}

impl Observation {
    fn rules(&self, i: usize, report: &mut Report) -> Option<(RuleTemplate, RuleTemplate)> {
        let path = format!("/observations/{i}");
        for (field, value) in [("mod", &self.module), ("phase", &self.phase)] {
            if value
                .as_deref()
                .is_some_and(|s| !gewylang_syntax::is_pipeline_identifier(s))
            {
                report.issue(
                    "invalid_name",
                    format!("{path}/{field}"),
                    "Invalid observation name.",
                    "Use a bare identifier without a leading colon.",
                    Value::Null,
                );
            }
        }
        if self.phase.is_some() && self.module.is_none() {
            report.issue(
                "missing_module",
                format!("{path}/mod"),
                "A named phase needs a module.",
                "Set mod on the observations that share this path.",
                Value::Null,
            );
        }
        let mut signal = |field: &str, result: Result<_, dsl::DslError>| {
            result.unwrap_or_else(|err| {
                report.issue(
                    "unknown_signal",
                    format!("{path}/{field}"),
                    CompilerFinding::from(&err).message,
                    "Choose a signal from catalog types stage or key_event.",
                    Value::Null,
                );
                None
            })
        };
        let stage = signal(
            "stage",
            dsl::parse_stage(self.stage.as_deref().unwrap_or("none")),
        );
        let event = signal(
            "event",
            dsl::parse_reason_key_event(self.event.as_deref().unwrap_or("none")),
        );
        // Limit recursion before entering the recursive predicate parser.
        if self.pred.len() > 4096 || !bounded_nesting(&self.pred) {
            report.issue(
                "predicate_limit",
                format!("{path}/pred"),
                "Predicate exceeds preflight limits.",
                "Use at most 4096 bytes and 12 nested predicate groups.",
                Value::Null,
            );
            return None;
        }
        let predicate = dsl::parse_flow_predicate(&self.pred)
            .map_err(|err| {
                report.issue(
                    "invalid_predicate",
                    format!("{path}/pred"),
                    CompilerFinding::from(&err).message,
                    "Use the raw example and supported kinds from catalog predicates.",
                    Value::Null,
                );
            })
            .ok()?;
        let rule = RuleTemplate {
            predicate,
            signal: stage,
            narrative: dsl::parse_narrative_template(self.narr.as_deref().unwrap_or("none")),
            dedupe: self.dedupe,
            module: self.module.clone(),
            phase: self.phase.clone(),
        };
        Some((
            rule.clone(),
            RuleTemplate {
                signal: event,
                ..rule
            },
        ))
    }
}

fn bounded_nesting(input: &str) -> bool {
    let mut depth = 0usize;
    for byte in input.bytes() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            _ => continue,
        }
        if depth > 12 {
            return false;
        }
    }
    true
}
