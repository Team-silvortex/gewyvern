use super::{ReasonProfile, RenderFormat, TemplateBinding};
use crate::ir::FlowPredicate;
use gewylang_ir::{ReasonPredicates, RulePredicates};

pub fn rule_predicates(binding: &TemplateBinding) -> RulePredicates<&FlowPredicate> {
    let template = &binding.template;
    RulePredicates {
        program: template
            .program_model
            .as_ref()
            .map(|m| m.rules.iter().map(|r| &r.predicate).collect()),
        reason: template.reason_profile.as_ref().map(|p| match p {
            ReasonProfile::Declarative(m) => {
                ReasonPredicates::Declarative(m.rules.iter().map(|r| &r.predicate).collect())
            }
            ReasonProfile::HandshakeL1 | ReasonProfile::UdpDatagramL1 => {
                ReasonPredicates::Builtin(p.id().to_owned())
            }
        }),
    }
}

pub fn render_rule_predicates(
    binding: &TemplateBinding,
    format: RenderFormat,
) -> Result<String, serde_json::Error> {
    let snapshot = rule_predicates(binding).snapshot()?;
    match format {
        RenderFormat::Text => Ok(snapshot.predicate_fingerprint),
        RenderFormat::Json => Ok(super::render::gewyc_surface_json(
            "ir.predicates",
            serde_json::to_string(&snapshot)?,
        )),
    }
}

pub fn render_predicate_diff(
    before: &TemplateBinding,
    after: &TemplateBinding,
    format: RenderFormat,
) -> Result<String, serde_json::Error> {
    let diff =
        gewylang_ir::diff_rule_predicates(&rule_predicates(before), &rule_predicates(after))?;
    match format {
        RenderFormat::Json => Ok(super::render::gewyc_surface_json(
            "ir.predicates.diff",
            serde_json::to_string(&diff)?,
        )),
        RenderFormat::Text => {
            let mut out = format!(
                "before: {}\nafter: {}",
                diff.before_fingerprint, diff.after_fingerprint
            );
            if diff.changes.is_empty() {
                out.push_str("\nidentical predicates");
            }
            for change in diff.changes {
                out.push_str(&format!("\n{} {}", change.kind, change.pointer));
            }
            if diff.truncated {
                out.push_str("\nadditional changes omitted");
            }
            Ok(out)
        }
    }
}
