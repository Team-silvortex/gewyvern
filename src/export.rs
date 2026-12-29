use crate::flow::{FlowSnapshot, ModuleFinding, ProgramFinding, ProgramFlow};
use crate::fragment::{AttachPlan, AttachReport, BindingDiagnostics, EvidenceTier};
use crate::ledger::{FactEnvelope, FactKindTag, invalid_groups};
use crate::reason::{ReasonChain, ReasonProfile};
use crate::runtime::{RejectedFact, RuntimeError, RuntimeSession, SessionConfig};
use crate::template::{
    FragmentParamValue, Template, WindowProfile, default_program_model_for_reason_profile,
};
use std::collections::BTreeMap;

mod attach_codec;
mod bundle_input;
mod capture_codec;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod capture_window;
mod fact_codec;
mod json;
#[cfg(not(target_family = "wasm"))]
pub(crate) use gewyvern_evidence::observations;
mod program_codec;
mod protocol_ir;
mod reason_codec;

use self::attach_codec::{
    attach_failure_summary_json, attach_plan_json, attach_report_json, binding_diagnostics_json,
    debug_summary_json, parse_attach_plan, parse_attach_report, parse_binding_diagnostics,
    parse_debug_summary,
};
use self::fact_codec::{
    fact_json, parse_fact, parse_rejected_fact, parse_rejected_fact_summary, rejected_fact_json,
    rejected_fact_summary_json,
};
pub(crate) use self::json::escape_json;
use self::json::{JsonParser, JsonValue};
use self::program_codec::{
    flow_json, module_finding_json, parse_flow, parse_module_finding, parse_program_finding,
    parse_program_flow, program_finding_json, program_flow_json,
};
pub use self::protocol_ir::ProtocolIr;
pub(crate) use self::protocol_ir::infer_protocol_ir;
use self::protocol_ir::{parse_protocol_ir, protocol_ir_json};
use self::reason_codec::{parse_reason, parse_reason_profile, reason_json, reason_profile_json};

#[derive(Clone, Debug, PartialEq)]
pub struct FragmentInventoryItem {
    pub id: String,
    pub version: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportBundle {
    pub template_id: String,
    pub ingest_trust_mode: String,
    pub capture: Option<crate::live_capture::CaptureSnapshot>,
    pub fragment_inventory: Vec<FragmentInventoryItem>,
    pub attach_plan: AttachPlan,
    pub attach_report: AttachReport,
    pub binding_diagnostics: BindingDiagnostics,
    pub attach_failure_summary: Vec<AttachFailureSummaryItem>,
    pub debug_summary: DebugSummary,
    pub window_profile: WindowProfile,
    pub reason_profile_id: String,
    pub reason_profile: ReasonProfile,
    pub fragment_params: BTreeMap<String, BTreeMap<String, FragmentParamValue>>,
    pub evidence_overrides: BTreeMap<FactKindTag, EvidenceTier>,
    pub facts: Vec<FactEnvelope>,
    pub rejected_facts: Vec<RejectedFact>,
    pub rejected_fact_summary: Vec<RejectedFactSummaryItem>,
    pub flows: Vec<FlowSnapshot>,
    pub program_flows: Vec<ProgramFlow>,
    pub protocol_ir: Vec<ProtocolIr>,
    pub program_timing: Option<gewylang_ir::TimingReport>,
    pub program_findings: Vec<ProgramFinding>,
    pub module_findings: Vec<ModuleFinding>,
    pub reasons: Vec<ReasonChain>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachFailureSummaryItem {
    pub hookpoint_kind: String,
    pub count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DebugSummary {
    pub fragments_loaded: u64,
    pub hookpoints_failed: u64,
    pub accepted_facts: u64,
    pub rejected_facts: u64,
    pub flows: u64,
    pub program_flows: u64,
    pub program_findings: u64,
    pub module_findings: u64,
    pub reasons: u64,
    pub degraded: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RejectedFactSummaryItem {
    pub fragment_id: String,
    pub reason: String,
    pub count: u64,
}

#[derive(Debug, PartialEq)]
pub enum ExportError {
    InvalidJson(String),
    InvalidShape(String),
    InvalidValue(String),
    Runtime(RuntimeError),
}

impl ExportBundle {
    pub fn replay(&self) -> Result<Self, ExportError> {
        validate_offload_groups(&self.facts)?;
        let reason_profile = self.reason_profile.clone();
        let template = Template {
            id: self.template_id.clone(),
            fragment_set: self
                .fragment_inventory
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            window_profile: Some(self.window_profile.clone()),
            reason_profile: Some(reason_profile.clone()),
            program_model: Some(default_program_model_for_reason_profile(&reason_profile)),
        };

        let config = SessionConfig::for_binding(crate::template::TemplateBinding {
            template,
            fragment_params: self.fragment_params.clone(),
            evidence_overrides: self.evidence_overrides.clone(),
        })
        .map_err(ExportError::Runtime)?;
        let session = RuntimeSession::start(config).map_err(ExportError::Runtime)?;
        let mut replay = session.replay_accepted(self)?;
        replay.ingest_trust_mode = self.ingest_trust_mode.clone();
        replay.capture = self.capture.clone();
        if self.capture.is_some() {
            replay.attach_plan = self.attach_plan.clone();
            replay.attach_report = self.attach_report.clone();
        }
        replay.binding_diagnostics = self.binding_diagnostics.clone();
        // Counts for the materialized vectors were rebuilt with the replay.
        // A prior non-capture replay has a fresh attach report, so its original
        // failed attachment counts may survive only in the recorded summaries.
        let summary = &mut replay.debug_summary;
        if self.capture.is_none()
            && self.attach_report.hookpoints_failed.is_empty()
            && !self.attach_failure_summary.is_empty()
        {
            summary.fragments_loaded = self.debug_summary.fragments_loaded;
            summary.hookpoints_failed = self.debug_summary.hookpoints_failed;
        } else {
            summary.fragments_loaded = self.attach_report.fragments_loaded.len() as u64;
            summary.hookpoints_failed = self.attach_report.hookpoints_failed.len() as u64;
        }
        summary.degraded |= self.debug_summary.degraded
            || summary.hookpoints_failed > 0
            || !self.attach_failure_summary.is_empty()
            || self
                .capture
                .as_ref()
                .is_some_and(|capture| capture.incomplete);
        Ok(replay)
    }

    pub fn to_json(&self) -> String {
        // Preserve the previous BTreeMap key order on the wire. Encode each
        // array item directly into the output and release it before the next.
        let mut root = json::ObjectWriter::new();
        root.array(
            "attach_failure_summary",
            self.attach_failure_summary
                .iter()
                .map(attach_failure_summary_json),
        );
        root.field("attach_plan", attach_plan_json(&self.attach_plan));
        root.field("attach_report", attach_report_json(&self.attach_report));
        root.field(
            "binding_diagnostics",
            binding_diagnostics_json(&self.binding_diagnostics),
        );
        if let Some(capture) = &self.capture {
            root.field("capture", capture_codec::encode(capture));
        }
        root.field("debug_summary", debug_summary_json(&self.debug_summary));
        root.field(
            "evidence_overrides",
            evidence_overrides_json(&self.evidence_overrides),
        );
        root.array("facts", self.facts.iter().map(fact_json));
        root.array("flows", self.flows.iter().map(flow_json));
        root.array(
            "fragment_inventory",
            self.fragment_inventory.iter().map(|item| {
                JsonValue::Object(BTreeMap::from([
                    ("id".into(), JsonValue::String(item.id.clone())),
                    ("version".into(), JsonValue::Number(item.version as i64)),
                ]))
            }),
        );
        root.field(
            "fragment_params",
            fragment_params_json(&self.fragment_params),
        );
        root.field(
            "ingest_trust_mode",
            JsonValue::String(self.ingest_trust_mode.clone()),
        );
        root.array(
            "module_findings",
            self.module_findings.iter().map(module_finding_json),
        );
        root.array(
            "program_findings",
            self.program_findings.iter().map(program_finding_json),
        );
        root.array(
            "program_flows",
            self.program_flows.iter().map(program_flow_json),
        );
        if let Some(timing) = &self.program_timing {
            let value = serde_json::to_value(timing)
                .ok()
                .and_then(|value| json::convert_json_value(value).ok())
                .unwrap_or(JsonValue::Null);
            root.field("program_timing", value);
        }
        root.array("protocol_ir", self.protocol_ir.iter().map(protocol_ir_json));
        root.field("reason_profile", reason_profile_json(&self.reason_profile));
        root.field(
            "reason_profile_id",
            JsonValue::String(self.reason_profile_id.clone()),
        );
        root.array("reasons", self.reasons.iter().map(reason_json));
        root.array(
            "rejected_fact_summary",
            self.rejected_fact_summary
                .iter()
                .map(rejected_fact_summary_json),
        );
        root.array(
            "rejected_facts",
            self.rejected_facts.iter().map(rejected_fact_json),
        );
        root.field("template_id", JsonValue::String(self.template_id.clone()));
        root.field(
            "window_profile",
            JsonValue::Object(BTreeMap::from([
                (
                    "duration_ms".into(),
                    JsonValue::Number(self.window_profile.duration_ms as i64),
                ),
                (
                    "id".into(),
                    JsonValue::String(self.window_profile.id.clone()),
                ),
                (
                    "lateness_ms".into(),
                    JsonValue::Number(self.window_profile.lateness_ms as i64),
                ),
            ])),
        );
        root.finish()
    }

    pub fn from_json(input: &str) -> Result<Self, ExportError> {
        let bundle_input::BundleInput {
            fields: root,
            facts,
        } = bundle_input::decode(input)?;

        let bundle = Self {
            capture: root.get("capture").map(capture_codec::decode).transpose()?,
            template_id: root
                .get("template_id")
                .ok_or_else(|| ExportError::InvalidShape("missing template_id".into()))?
                .as_str()?
                .to_string(),
            ingest_trust_mode: root
                .get("ingest_trust_mode")
                .map(|value| value.as_str())
                .transpose()?
                .unwrap_or("unspecified")
                .to_string(),
            fragment_inventory: root
                .get("fragment_inventory")
                .ok_or_else(|| ExportError::InvalidShape("missing fragment_inventory".into()))?
                .as_array()?
                .iter()
                .map(parse_fragment_inventory)
                .collect::<Result<Vec<_>, _>>()?,
            attach_plan: parse_attach_plan(
                root.get("attach_plan")
                    .ok_or_else(|| ExportError::InvalidShape("missing attach_plan".into()))?,
            )?,
            attach_report: parse_attach_report(
                root.get("attach_report")
                    .ok_or_else(|| ExportError::InvalidShape("missing attach_report".into()))?,
            )?,
            binding_diagnostics: parse_binding_diagnostics(
                root.get("binding_diagnostics").ok_or_else(|| {
                    ExportError::InvalidShape("missing binding_diagnostics".into())
                })?,
            )?,
            attach_failure_summary: root
                .get("attach_failure_summary")
                .ok_or_else(|| ExportError::InvalidShape("missing attach_failure_summary".into()))?
                .as_array()?
                .iter()
                .map(parse_attach_failure_summary)
                .collect::<Result<Vec<_>, _>>()?,
            debug_summary: parse_debug_summary(
                root.get("debug_summary")
                    .ok_or_else(|| ExportError::InvalidShape("missing debug_summary".into()))?,
            )?,
            window_profile: parse_window_profile(
                root.get("window_profile")
                    .ok_or_else(|| ExportError::InvalidShape("missing window_profile".into()))?,
            )?,
            reason_profile_id: root
                .get("reason_profile_id")
                .ok_or_else(|| ExportError::InvalidShape("missing reason_profile_id".into()))?
                .as_str()?
                .to_string(),
            reason_profile: if let Some(value) = root.get("reason_profile") {
                parse_reason_profile(value)?
            } else {
                let id = root
                    .get("reason_profile_id")
                    .ok_or_else(|| ExportError::InvalidShape("missing reason_profile_id".into()))?
                    .as_str()?;
                ReasonProfile::from_id(id)
                    .ok_or_else(|| ExportError::InvalidValue("unknown reason profile".into()))?
            },
            fragment_params: parse_fragment_params(
                root.get("fragment_params")
                    .unwrap_or(&JsonValue::Object(BTreeMap::new())),
            )?,
            evidence_overrides: parse_evidence_overrides(
                root.get("evidence_overrides")
                    .unwrap_or(&JsonValue::Object(BTreeMap::new())),
            )?,
            facts: facts?,
            rejected_facts: root
                .get("rejected_facts")
                .ok_or_else(|| ExportError::InvalidShape("missing rejected_facts".into()))?
                .as_array()?
                .iter()
                .map(parse_rejected_fact)
                .collect::<Result<Vec<_>, _>>()?,
            rejected_fact_summary: root
                .get("rejected_fact_summary")
                .ok_or_else(|| ExportError::InvalidShape("missing rejected_fact_summary".into()))?
                .as_array()?
                .iter()
                .map(parse_rejected_fact_summary)
                .collect::<Result<Vec<_>, _>>()?,
            flows: root
                .get("flows")
                .ok_or_else(|| ExportError::InvalidShape("missing flows".into()))?
                .as_array()?
                .iter()
                .map(parse_flow)
                .collect::<Result<Vec<_>, _>>()?,
            program_flows: root
                .get("program_flows")
                .ok_or_else(|| ExportError::InvalidShape("missing program_flows".into()))?
                .as_array()?
                .iter()
                .map(parse_program_flow)
                .collect::<Result<Vec<_>, _>>()?,
            program_timing: root
                .get("program_timing")
                .map(|value| {
                    serde_json::from_str(&value.render())
                        .map_err(|err| ExportError::InvalidValue(format!("program_timing: {err}")))
                })
                .transpose()?,
            protocol_ir: root
                .get("protocol_ir")
                .unwrap_or(&JsonValue::Array(vec![]))
                .as_array()?
                .iter()
                .map(parse_protocol_ir)
                .collect::<Result<Vec<_>, _>>()?,
            program_findings: root
                .get("program_findings")
                .ok_or_else(|| ExportError::InvalidShape("missing program_findings".into()))?
                .as_array()?
                .iter()
                .map(parse_program_finding)
                .collect::<Result<Vec<_>, _>>()?,
            module_findings: root
                .get("module_findings")
                .ok_or_else(|| ExportError::InvalidShape("missing module_findings".into()))?
                .as_array()?
                .iter()
                .map(parse_module_finding)
                .collect::<Result<Vec<_>, _>>()?,
            reasons: root
                .get("reasons")
                .ok_or_else(|| ExportError::InvalidShape("missing reasons".into()))?
                .as_array()?
                .iter()
                .map(parse_reason)
                .collect::<Result<Vec<_>, _>>()?,
        };
        if let Some(timing) = &bundle.program_timing
            && (!timing.valid()
                || !timing.fits_window(bundle.window_profile.duration_ms)
                || bundle.program_flows.iter().any(|flow| {
                    flow.partitions.as_ref().is_some_and(|batch| {
                        timing.branches.is_none() || (batch.truncated && !timing.truncated)
                    })
                })
                || timing.branches.as_ref().is_some_and(|branches| {
                    !branches.matches_outcomes(
                        bundle.program_flows.iter().flat_map(|flow| {
                            flow.branch_outcomes().iter().map(move |outcome| {
                                let phases = outcome
                                    .stages
                                    .iter()
                                    .filter_map(|&i| flow.stages.get(i)?.phase.as_deref());
                                (outcome, phases)
                            })
                        }),
                        timing.truncated,
                    )
                }))
        {
            return Err(ExportError::InvalidValue(
                "inconsistent program_timing".into(),
            ));
        }
        validate_offload_groups(&bundle.facts)?;
        Ok(bundle)
    }
}

pub fn fact_to_json(fact: &FactEnvelope) -> String {
    fact_json(fact).render()
}

fn validate_offload_groups(facts: &[FactEnvelope]) -> Result<(), ExportError> {
    if invalid_groups(facts).is_empty() {
        Ok(())
    } else {
        Err(ExportError::InvalidValue(
            "incomplete, duplicate or conflicting UDP offload group".into(),
        ))
    }
}

pub fn fact_from_json(input: &str) -> Result<FactEnvelope, ExportError> {
    let value = JsonParser::new(input).parse()?;
    parse_fact(&value)
}

fn fragment_params_json(
    fragment_params: &BTreeMap<String, BTreeMap<String, FragmentParamValue>>,
) -> JsonValue {
    JsonValue::Object(BTreeMap::from_iter(fragment_params.iter().map(
        |(fragment_id, params)| {
            (
                fragment_id.clone(),
                JsonValue::Object(BTreeMap::from_iter(params.iter().map(|(key, value)| {
                    let json = match value {
                        FragmentParamValue::Bool(value) => JsonValue::Bool(*value),
                        FragmentParamValue::U64(value) => JsonValue::Number(*value as i64),
                        FragmentParamValue::String(value) => JsonValue::String(value.clone()),
                    };
                    (key.clone(), json)
                }))),
            )
        },
    )))
}

fn evidence_overrides_json(evidence_overrides: &BTreeMap<FactKindTag, EvidenceTier>) -> JsonValue {
    JsonValue::Object(BTreeMap::from_iter(evidence_overrides.iter().map(
        |(fact_kind, tier)| {
            (
                fact_kind.to_string(),
                JsonValue::String(match tier {
                    EvidenceTier::CoreRequirement => "core_requirement".into(),
                    EvidenceTier::OptionalEnhancement => "optional_enhancement".into(),
                }),
            )
        },
    )))
}

fn parse_fragment_params(
    value: &JsonValue,
) -> Result<BTreeMap<String, BTreeMap<String, FragmentParamValue>>, ExportError> {
    let object = value.as_object()?;
    object
        .iter()
        .map(|(fragment_id, params)| {
            let params = params.as_object()?;
            let parsed = params
                .iter()
                .map(|(key, value)| {
                    let value = match value {
                        JsonValue::Bool(value) => FragmentParamValue::Bool(*value),
                        JsonValue::Number(value) => FragmentParamValue::U64(*value as u64),
                        JsonValue::String(value) => FragmentParamValue::String(value.clone()),
                        _ => {
                            return Err(ExportError::InvalidShape(format!(
                                "fragment_params.{fragment_id}.{key}"
                            )));
                        }
                    };
                    Ok((key.clone(), value))
                })
                .collect::<Result<BTreeMap<_, _>, _>>()?;
            Ok((fragment_id.clone(), parsed))
        })
        .collect()
}

fn parse_evidence_overrides(
    value: &JsonValue,
) -> Result<BTreeMap<FactKindTag, EvidenceTier>, ExportError> {
    value
        .as_object()?
        .iter()
        .map(|(fact_kind, value)| {
            let fact_kind = FactKindTag::from_str(fact_kind).ok_or_else(|| {
                ExportError::InvalidValue(format!("unknown fact kind '{fact_kind}'"))
            })?;
            let tier = match value.as_str()? {
                "core_requirement" => EvidenceTier::CoreRequirement,
                "optional_enhancement" => EvidenceTier::OptionalEnhancement,
                other => {
                    return Err(ExportError::InvalidValue(format!(
                        "unknown evidence tier '{other}'"
                    )));
                }
            };
            Ok((fact_kind, tier))
        })
        .collect()
}

fn parse_fragment_inventory(value: &JsonValue) -> Result<FragmentInventoryItem, ExportError> {
    let object = value.as_object()?;
    Ok(FragmentInventoryItem {
        id: object
            .get("id")
            .ok_or_else(|| ExportError::InvalidShape("fragment_inventory.id".into()))?
            .as_str()?
            .to_string(),
        version: object
            .get("version")
            .ok_or_else(|| ExportError::InvalidShape("fragment_inventory.version".into()))?
            .as_i64()? as u32,
    })
}

fn parse_window_profile(value: &JsonValue) -> Result<WindowProfile, ExportError> {
    let object = value.as_object()?;
    Ok(WindowProfile {
        id: object
            .get("id")
            .ok_or_else(|| ExportError::InvalidShape("window_profile.id".into()))?
            .as_str()?
            .to_string(),
        duration_ms: object
            .get("duration_ms")
            .ok_or_else(|| ExportError::InvalidShape("window_profile.duration_ms".into()))?
            .as_i64()? as u64,
        lateness_ms: object
            .get("lateness_ms")
            .ok_or_else(|| ExportError::InvalidShape("window_profile.lateness_ms".into()))?
            .as_i64()? as u64,
    })
}

fn parse_attach_failure_summary(
    value: &JsonValue,
) -> Result<AttachFailureSummaryItem, ExportError> {
    let object = value.as_object()?;
    Ok(AttachFailureSummaryItem {
        hookpoint_kind: object
            .get("hookpoint_kind")
            .ok_or_else(|| {
                ExportError::InvalidShape("attach_failure_summary.hookpoint_kind".into())
            })?
            .as_str()?
            .to_string(),
        count: object
            .get("count")
            .ok_or_else(|| ExportError::InvalidShape("attach_failure_summary.count".into()))?
            .as_i64()? as u64,
    })
}
