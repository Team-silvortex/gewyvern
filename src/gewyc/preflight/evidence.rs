use super::{Draft, Report};
use crate::fragment::{
    MAX_SAMPLE_PREFIX, RegistryError, builtin_registry_ref, fragment_param_type_matches,
};
use crate::ledger::FactKindTag;
use crate::template::{FragmentParamValue, TemplateBinding};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn parameter_path(id: &str) -> String {
    format!("/parameters/{}", id.replace('~', "~0").replace('/', "~1"))
}

pub(super) fn check(
    draft: &Draft,
    binding: &mut TemplateBinding,
    indices: &[usize],
    report: &mut Report,
) {
    let registry = builtin_registry_ref();
    let selected = &mut binding.template.fragment_set;
    for (i, id) in draft.fragments.iter().enumerate() {
        if registry.descriptor(id).is_none() {
            report.issue(
                "unknown_fragment",
                format!("/fragments/{i}"),
                "Unknown fragment.",
                "Pick an ID from catalog fragments.",
                Value::Null,
            );
        } else {
            selected.push(id.clone());
        }
    }
    if let Err(err) = registry.plan(selected.iter().map(String::as_str)) {
        match err {
            RegistryError::MissingCoverage(facts) => {
                for fact in facts {
                    missing_fact(report, "/fragments", fact);
                }
            }
            RegistryError::HookConflict(msg) | RegistryError::FactConflict(msg) => {
                report.issue(
                    "fragment_conflict",
                    "/fragments",
                    msg,
                    "Select only one owner for each hook and fact kind.",
                    Value::Null,
                );
            }
            _ => report.issue(
                "fragment_plan",
                "/fragments",
                "Cannot plan fragments.",
                "Review fragment IDs and their dependencies.",
                Value::Null,
            ),
        }
    }
    for (id, value) in &draft.parameters {
        let path = parameter_path(id);
        let (fragment, key) = id.split_once('.').unwrap_or_default();
        let Some(spec) = registry
            .descriptor(fragment)
            .and_then(|desc| desc.params.iter().find(|p| p.key == key))
        else {
            report.issue(
                "unknown_parameter",
                path,
                "Unknown fragment parameter.",
                "Use a fully qualified ID from catalog parameters.",
                Value::Null,
            );
            continue;
        };
        if !selected.iter().any(|f| f == fragment) {
            report.issue(
                "parameter_fragment",
                &path,
                "Parameter owner is not selected.",
                "Add the owning fragment or remove this parameter.",
                json!({"fragment":fragment}),
            );
        }
        let param = match value {
            // The host reads a lone decimal offset as an integer even when quoted.
            Value::String(s) if key == "sample_payload_offsets" => Some(s.parse().map_or_else(
                |_| FragmentParamValue::String(s.clone()),
                FragmentParamValue::U64,
            )),
            Value::String(s) => Some(FragmentParamValue::String(s.clone())),
            Value::Number(n) => n.as_u64().map(FragmentParamValue::U64),
            Value::Bool(b) => Some(FragmentParamValue::Bool(*b)),
            _ => None,
        };
        let Some(param) = param.filter(|p| fragment_param_type_matches(spec, p)) else {
            report.issue(
                "parameter_type",
                path,
                "Invalid fragment parameter type.",
                "Use one of the accepted JSON types.",
                json!({"accepted_types":spec.accepted_types()
                    .iter().map(|t| t.label()).collect::<Vec<_>>()}),
            );
            continue;
        };
        if key == "sample_payload_offsets" && !valid_offsets(&param) {
            report.issue(
                "invalid_offsets",
                path,
                "Invalid sample range or offset.",
                "Use a u16, comma-separated u16 offsets, or an exclusive prefix 0..N.",
                json!({"min_prefix":1, "max_prefix":MAX_SAMPLE_PREFIX}),
            );
            continue;
        }
        binding
            .fragment_params
            .entry(fragment.into())
            .or_default()
            .insert(key.into(), param);
    }

    // Require coverage for *every* proposed observation, not just one rule
    // per model. The same predicate appears on both sides of observe.
    let Ok(diagnostics) = registry.binding_diagnostics(binding) else {
        report.issue(
            "evidence_unavailable",
            "/fragments",
            "Cannot resolve evidence.",
            "Check all selected fragments.",
            Value::Null,
        );
        return;
    };
    let mut missing = BTreeSet::new();
    let mut affected = BTreeSet::new();
    for model in diagnostics
        .program_model
        .iter()
        .chain(&diagnostics.reason_model)
    {
        for rule in &model.rules {
            let index = indices[rule.rule_index];
            for &fact in &rule.missing_facts {
                missing.insert((index, fact));
            }
            if !rule.unsupported_payload_offsets.is_empty() {
                affected.insert(index);
            }
        }
    }
    for (index, fact) in missing {
        missing_fact(report, &format!("/observations/{index}"), fact);
    }
    if !affected.is_empty() {
        let selected = &binding.template.fragment_set;
        let has_packet_producer = registry
            .descriptors()
            .any(|d| selected.contains(&d.id) && d.emits.contains(&FactKindTag::PacketMeta));
        let candidates = registry
            .descriptors()
            .filter(|d| d.params.iter().any(|p| p.key == "sample_payload_offsets"))
            .filter(|d| !has_packet_producer || selected.contains(&d.id))
            .map(|d| format!("{}.sample_payload_offsets", d.id))
            .collect::<Vec<_>>();
        let summary = registry.payload_offset_support_summary(binding, &diagnostics);
        let offsets = summary
            .sampled_offsets
            .iter()
            .chain(&summary.unsupported_offsets)
            .copied()
            .collect::<BTreeSet<_>>();
        // Never turn a sparse byte test into a request for the intervening bytes.
        let suggested = if offsets.len() <= usize::from(MAX_SAMPLE_PREFIX)
            && offsets
                .last()
                .is_some_and(|&n| usize::from(n) + 1 == offsets.len())
        {
            format!("0..{}", offsets.len())
        } else {
            offsets
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        if let Some(candidate) = &mut report.candidate
            && let [parameter] = candidates.as_slice()
            && let Some((owner, key)) = parameter.split_once('.')
            && selected.iter().any(|id| id == owner)
            && (!draft.parameters.contains_key(parameter)
                || binding
                    .fragment_params
                    .get(owner)
                    .is_some_and(|p| p.contains_key(key)))
        {
            candidate.sample(parameter, &suggested);
        }
        report.issue(
            "missing_samples",
            "/parameters",
            "Packet samples do not cover every predicate.",
            "Extend the packet producer's sample offsets; preserve any existing offsets.",
            json!({"observations":affected, "parameters":candidates, "missing_count":summary.unsupported_offsets.len(),
                "suggested_offsets":suggested}),
        );
    }
}

fn missing_fact(report: &mut Report, path: &str, fact: FactKindTag) {
    let producers = builtin_registry_ref()
        .descriptors()
        .filter(|d| d.emits.contains(&fact))
        .map(|d| &d.id)
        .collect::<Vec<_>>();
    if let Some(candidate) = &mut report.candidate
        && let [producer] = producers.as_slice()
    {
        candidate.require_fragment(producer);
    }
    report.issue(
        "missing_fact",
        path,
        format!("Missing {fact} evidence."),
        "Select one producer and satisfy its own fragment requirements.",
        json!({"fact":fact.to_string(), "producers":producers}),
    );
}

fn valid_offsets(value: &FragmentParamValue) -> bool {
    match value {
        FragmentParamValue::U64(n) => u16::try_from(*n).is_ok(),
        FragmentParamValue::String(s) => match s.trim().strip_prefix("0..") {
            Some(n) => n
                .parse::<u16>()
                .is_ok_and(|v| (1..=MAX_SAMPLE_PREFIX).contains(&v)),
            None => s.split(',').all(|n| n.trim().parse::<u16>().is_ok()),
        },
        FragmentParamValue::Bool(_) => false,
    }
}
