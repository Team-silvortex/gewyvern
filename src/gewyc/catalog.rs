//! Read-only authoring metadata for this compiler and its built-in host.
mod constraints;
mod predicates;
#[cfg(test)]
mod tests;

use super::{RenderFormat, render::gewyc_surface_json};
use crate::fragment::{FragmentParamType, builtin_registry_ref};
use crate::ir::{SignalKind, UdpMessageKind};
use crate::program::UdpTransactionSpec;
use gewylang_contract::{
    GEWYLANG_LANGUAGE_ID, GEWYLANG_SYNTAX_VERSION, RetryPolicy, TransactionPlan,
};
use gewylang_syntax::{PipelineValueKind, pipeline_value_kind_text};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Section = BTreeMap<String, Value>;
type Provider = (&'static str, fn() -> Section);
const SECTIONS: &[Provider] = &[
    ("predicates", predicates::families),
    ("ports", ports),
    ("fragments", fragments),
    ("parameters", parameters),
    ("types", types),
    ("transactions", transactions),
    ("constraints", constraints::steps),
];

/// No source file, filesystem scan, or runtime session is needed for discovery.
pub fn render_catalog(
    section: Option<&str>,
    name: Option<&str>,
    format: RenderFormat,
) -> Result<String, String> {
    let mut payload = json!({
        "language": GEWYLANG_LANGUAGE_ID,
        "syntax_version": GEWYLANG_SYNTAX_VERSION,
        "compiler_version": env!("CARGO_PKG_VERSION"),
    });
    let mut lines = Vec::new();
    let Some(section) = section else {
        if name.is_some() {
            return Err("catalog entry requires a section".into());
        }
        let mut index = BTreeMap::new();
        for &(key, build) in SECTIONS {
            let names = build().into_keys().collect::<Vec<_>>();
            if format == RenderFormat::Text {
                lines.push(format!("{key}: {}", names.join(", ")));
            }
            index.insert(key, names);
        }
        payload["index"] = json!(index);
        return Ok(match format {
            RenderFormat::Json => gewyc_surface_json("catalog", payload.to_string()),
            RenderFormat::Text => lines.join("\n"),
        });
    };
    if section == "all" && name.is_some() {
        return Err("catalog all does not accept an entry name".into());
    }
    let mut sections = BTreeMap::new();
    for &(key, build) in SECTIONS {
        if section != "all" && section != key {
            continue;
        }
        let mut entries = build();
        if let Some(name) = name {
            let item = entries
                .remove(name)
                .ok_or_else(|| format!("unknown {key} entry '{name}'; run gewyc catalog {key}"))?;
            entries = BTreeMap::from([(name.to_owned(), item)]);
        }
        if key == "predicates" {
            predicates::add_requirements(&mut entries)?;
        }
        if format == RenderFormat::Text {
            for (id, value) in &entries {
                lines.push(format!("{key} {id}: {value}"));
            }
        }
        sections.insert(key, entries);
    }
    if sections.is_empty() {
        return Err(format!(
            "unknown catalog section '{section}'; run gewyc catalog"
        ));
    }
    payload["sections"] = json!(sections);
    Ok(match format {
        RenderFormat::Json => gewyc_surface_json("catalog", payload.to_string()),
        RenderFormat::Text => lines.join("\n"),
    })
}

fn ports() -> Section {
    crate::dsl::NAMED_PORTS
        .iter()
        .map(|&(name, port)| (name.into(), json!(port)))
        .collect()
}

fn fragments() -> Section {
    builtin_registry_ref().descriptors().map(|d| {
        (d.id.clone(), json!({
            "version": d.version,
            "emits": d.emits.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "requires": d.requires.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "parameters": d.params.iter().map(|p| format!("{}.{}", d.id, p.key)).collect::<Vec<_>>(),
        }))
    }).collect()
}

fn parameters() -> Section {
    let mut entries = Section::new();
    for desc in builtin_registry_ref().descriptors() {
        for param in &desc.params {
            let mut spec = json!({
                "fragment": desc.id,
                "declared_type": param.value_type.label(),
                "accepted_types": param.accepted_types().iter().map(FragmentParamType::label).collect::<Vec<_>>(),
            });
            if param.key == "sample_payload_offsets" {
                spec["forms"] = json!({"single":"u16", "csv":"u16,...", "prefix":"0..N", "end_exclusive":true, "min_prefix":1, "max_prefix":crate::fragment::MAX_SAMPLE_PREFIX});
            }
            entries.insert(format!("{}.{}", desc.id, param.key), spec);
        }
    }
    entries
}

fn types() -> Section {
    use PipelineValueKind::*;
    PipelineValueKind::ALL.iter().map(|&kind| {
        let spec = match kind {
            Atom => json!({"example":":client"}),
            Bool => json!({"values":[true,false]}),
            U64 => json!({"format":"unsigned_decimal", "example":1000}),
            Predicate => json!({"see":"predicates", "example":"\"datagram_observed:udp\""}),
            Narrative => json!({
                "values":crate::dsl::BUILTIN_NARRATIVES.iter().map(|(name,_)| name).collect::<Vec<_>>(),
                "custom":"static:<text>",
            }),
            Stage | KeyEvent => json!({"values":SignalKind::ALL.iter().map(SignalKind::id).chain(["none"]).collect::<Vec<_>>()}),
            Phase => json!({"example":":send_request", "requires":"module"}),
        };
        (pipeline_value_kind_text(kind).into(),spec)
    }).collect()
}

fn transactions() -> Section {
    let mut entries = Section::new();
    for &kind in UdpMessageKind::ALL {
        let Some(spec) = UdpTransactionSpec::for_kind(kind) else {
            continue;
        };
        let fields = spec
            .required
            .iter()
            .chain(spec.optional)
            .map(|(name, field)| (*name, field.value_type()))
            .collect::<BTreeMap<_, _>>();
        let pairs = kind.identity_pairs().iter().map(|pair| {
            let selectable = pair.operation == Some(kind);
            json!({
                "request":pair.request.0, "reply":pair.reply.0,
                "actions": if selectable { &["complete","consume"][..] } else { &["consume"][..] },
            })
        }).collect::<Vec<_>>();
        let follow = spec.follow.map(|[request, reply, next, field]| {
            json!({
                "request":request, "reply":reply, "next_request":next, "field":field
            })
        });
        let retry = match spec.retry {
            RetryPolicy::Ambiguous => &["ambiguous"][..],
            RetryPolicy::Coalesce => &["coalesce", "ambiguous"][..],
        };
        entries.insert(
            kind.label().into(),
            json!({
                "key": {
                    "required":spec.required.iter().map(|f| f.0).collect::<Vec<_>>(),
                    "optional":spec.optional.iter().map(|f| f.0).collect::<Vec<_>>(),
                    "types":fields, "max_fields":TransactionPlan::MAX_KEY_FIELDS,
                },
                "retry":retry, "timing":spec.timing, "replies":pairs, "follow":follow,
                "sample_prefix_bytes":kind.sample_len(),
            }),
        );
    }
    entries
}
