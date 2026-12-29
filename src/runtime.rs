use crate::export::{ExportBundle, ExportError};
use crate::flow::FlowSnapshot;
use crate::fragment::{
    AttachFailure, AttachPlan, AttachReport, BindingDiagnostics, EvidenceTier, FragmentRegistry,
    RegistryError, builtin_registry, summarize_attach_failures,
};
use crate::ledger::{FactEnvelope, FactId, FactIndex, FactKind, FactKindTag};
use crate::loader::{LinuxProbeLoader, Loader, LoaderError};
use crate::machine_error::{ErrorCategory, MachineError};
use crate::program::{ProgramModel, build_program_flows_indexed};
use crate::reason::{ReasonChain, ReasonProfile, build_reason_chains_indexed};
use crate::template::{
    FragmentParamValue, Template, TemplateBinding, TemplateError, WindowProfile,
};
use gewylang_ir::{EventWindow, OutsideWindow};
use std::collections::BTreeMap;
use std::time::SystemTime;

mod analysis;
mod flows;
mod offload;

use self::analysis::{build_program_findings, summarize_module_findings};
pub use self::flows::build_flow_snapshots;

/// Immutable protocol metadata for a caller-owned analysis scope.
/// Reuse across batches to avoid rescanning the registry; rediscover explicitly
/// when registry changes should become visible. No process-global cache is used.
/// The default context skips catalog enrichment for in-memory replay.
#[derive(Clone, Debug, Default)]
pub struct RuntimeExportContext {
    protocol_summaries: Vec<crate::protocol_profiles::ProtocolSummary>,
}

impl RuntimeExportContext {
    pub fn discover() -> Self {
        Self::from_protocol_catalog(&crate::protocol_profiles::ProtocolCatalogSnapshot::discover())
    }

    pub fn from_protocol_catalog(
        catalog: &crate::protocol_profiles::ProtocolCatalogSnapshot,
    ) -> Self {
        Self {
            protocol_summaries: catalog.protocol_summaries(),
        }
    }

    /// Metadata used for this scope's protocol IR, including an intentionally
    /// empty catalog. Consumers must not fall back to a newer registry on miss.
    pub fn protocol_summaries(&self) -> &[crate::protocol_profiles::ProtocolSummary] {
        &self.protocol_summaries
    }
}

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub template: Template,
    pub registry: FragmentRegistry,
    pub attach_failures: Vec<AttachFailure>,
    pub fragment_params: BTreeMap<String, BTreeMap<String, FragmentParamValue>>,
    pub evidence_overrides: BTreeMap<FactKindTag, EvidenceTier>,
}

#[derive(Clone, Debug)]
pub struct RuntimeSession {
    template: Template,
    window_profile: WindowProfile,
    reason_profile: ReasonProfile,
    program_model: ProgramModel,
    attach_plan: AttachPlan,
    attach_report: AttachReport,
    binding_diagnostics: BindingDiagnostics,
    fragment_params: BTreeMap<String, BTreeMap<String, FragmentParamValue>>,
    evidence_overrides: BTreeMap<FactKindTag, EvidenceTier>,
    facts: Vec<FactEnvelope>,
    rejected_facts: Vec<RejectedFact>,
    window: Option<EventWindow>,
    facts_need_sort: bool,
    has_udp_offload: bool,
}

struct ExportState {
    template_id: String,
    attach_plan: AttachPlan,
    attach_report: AttachReport,
    binding_diagnostics: BindingDiagnostics,
    window_profile: WindowProfile,
    reason_profile: ReasonProfile,
    fragment_params: BTreeMap<String, BTreeMap<String, FragmentParamValue>>,
    evidence_overrides: BTreeMap<FactKindTag, EvidenceTier>,
    facts: Vec<FactEnvelope>,
    rejected_facts: Vec<RejectedFact>,
}

struct ExportAnalysis {
    attach_failure_summary: Vec<crate::export::AttachFailureSummaryItem>,
    rejected_fact_summary: Vec<crate::export::RejectedFactSummaryItem>,
    flows: Vec<FlowSnapshot>,
    program_flows: Vec<crate::flow::ProgramFlow>,
    protocol_ir: Vec<crate::export::ProtocolIr>,
    program_timing: Option<gewylang_ir::TimingReport>,
    program_findings: Vec<crate::flow::ProgramFinding>,
    module_findings: Vec<crate::flow::ModuleFinding>,
    reasons: Vec<ReasonChain>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum RuntimeError {
    InvalidTemplate(TemplateError),
    Registry(RegistryError),
    Loader(LoaderError),
}

impl RuntimeError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidTemplate(_) => "runtime_template_invalid",
            Self::Registry(_) => "runtime_registry_invalid",
            Self::Loader(_) => "runtime_loader_failed",
        }
    }

    pub const fn category(&self) -> ErrorCategory {
        match self {
            Self::InvalidTemplate(_) => ErrorCategory::Input,
            Self::Registry(_) => ErrorCategory::Configuration,
            Self::Loader(_) => ErrorCategory::Environment,
        }
    }

    pub const fn retryable(&self) -> bool {
        matches!(self, Self::Loader(_))
    }
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTemplate(error) => {
                write!(formatter, "{}: {error:?}", self.code())
            }
            Self::Registry(error) => write!(formatter, "{}: {error:?}", self.code()),
            Self::Loader(error) => write!(formatter, "{}: {error:?}", self.code()),
        }
    }
}

impl std::error::Error for RuntimeError {}

impl From<RuntimeError> for MachineError {
    fn from(error: RuntimeError) -> Self {
        let code = error.code();
        let category = error.category();
        let retryable = error.retryable();
        let exit_code = if matches!(&error, RuntimeError::Loader(_)) {
            1
        } else {
            2
        };
        Self::new(code, category, error.to_string(), retryable, exit_code)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RejectedFact {
    pub id: FactId,
    pub fragment_id: String,
    pub reason: RejectedFactReason,
}

impl RejectedFact {
    fn take(fact: &mut FactEnvelope, reason: RejectedFactReason) -> Self {
        Self {
            id: fact.id,
            fragment_id: std::mem::take(&mut fact.fragment_id),
            reason,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RejectedFactReason {
    FragmentNotLoaded,
    FilteredByFragmentParam,
    BeforeWindowStart,
    AfterLatenessCutoff,
    InvalidUdpOffload,
    IncompleteUdpOffload,
    ConflictingUdpOffload,
    DuplicateUdpOffload,
}

impl From<OutsideWindow> for RejectedFactReason {
    fn from(outside: OutsideWindow) -> Self {
        match outside {
            OutsideWindow::BeforeStart => Self::BeforeWindowStart,
            OutsideWindow::AfterCutoff => Self::AfterLatenessCutoff,
        }
    }
}

impl RejectedFactReason {
    pub fn label(&self) -> &'static str {
        match self {
            Self::FragmentNotLoaded => "fragment_not_loaded",
            Self::FilteredByFragmentParam => "filtered_by_fragment_param",
            Self::BeforeWindowStart => "before_window_start",
            Self::AfterLatenessCutoff => "after_lateness_cutoff",
            Self::InvalidUdpOffload => "invalid_udp_offload",
            Self::IncompleteUdpOffload => "incomplete_udp_offload",
            Self::ConflictingUdpOffload => "conflicting_udp_offload",
            Self::DuplicateUdpOffload => "duplicate_udp_offload",
        }
    }
}

pub fn summarize_rejected_facts(
    rejected_facts: &[RejectedFact],
) -> Vec<crate::export::RejectedFactSummaryItem> {
    let mut counts = BTreeMap::<(&str, &'static str), u64>::new();

    for rejected in rejected_facts {
        *counts
            .entry((&rejected.fragment_id, rejected.reason.label()))
            .or_default() += 1;
    }

    counts
        .into_iter()
        .map(
            |((fragment_id, reason), count)| crate::export::RejectedFactSummaryItem {
                fragment_id: fragment_id.to_owned(),
                reason: reason.into(),
                count,
            },
        )
        .collect()
}

impl SessionConfig {
    pub fn for_template(template: Template) -> Result<Self, RuntimeError> {
        template.validate().map_err(RuntimeError::InvalidTemplate)?;
        Ok(Self {
            template,
            registry: builtin_registry(),
            attach_failures: Vec::new(),
            fragment_params: BTreeMap::new(),
            evidence_overrides: BTreeMap::new(),
        })
    }

    pub fn for_binding(binding: TemplateBinding) -> Result<Self, RuntimeError> {
        binding.validate().map_err(RuntimeError::InvalidTemplate)?;
        let registry = builtin_registry();
        registry
            .validate_binding(&binding)
            .map_err(RuntimeError::Registry)?;
        Ok(Self {
            template: binding.template,
            registry,
            attach_failures: Vec::new(),
            fragment_params: binding.fragment_params,
            evidence_overrides: binding.evidence_overrides,
        })
    }
}

impl RuntimeSession {
    pub fn start_with_loader<L: Loader>(
        config: SessionConfig,
        loader: &L,
    ) -> Result<Self, RuntimeError> {
        let attach_plan = config
            .registry
            .plan(config.template.fragment_set.iter().map(String::as_str))
            .map_err(RuntimeError::Registry)?;

        let mut config = config;
        config.attach_failures = loader
            .collect_failures(&attach_plan)
            .map_err(RuntimeError::Loader)?;
        Self::start(config)
    }

    pub fn start_with_linux_kernel_probes(config: SessionConfig) -> Result<Self, RuntimeError> {
        Self::start_with_loader(config, &LinuxProbeLoader::kernel())
    }

    pub fn start_with_linux_tracepoint_probes(config: SessionConfig) -> Result<Self, RuntimeError> {
        Self::start_with_loader(config, &LinuxProbeLoader::tracepoints_only())
    }

    pub fn start_with_linux_tracepoint_smoke(
        config: SessionConfig,
        hookpoint_name: &'static str,
    ) -> Result<Self, RuntimeError> {
        Self::start_with_loader(
            config,
            &LinuxProbeLoader::single_tracepoint_smoke(hookpoint_name),
        )
    }

    pub fn start(config: SessionConfig) -> Result<Self, RuntimeError> {
        config
            .template
            .validate()
            .map_err(RuntimeError::InvalidTemplate)?;
        let window_profile =
            config
                .template
                .window_profile
                .clone()
                .ok_or(RuntimeError::InvalidTemplate(
                    TemplateError::MissingWindowProfile,
                ))?;
        let reason_profile =
            config
                .template
                .reason_profile
                .clone()
                .ok_or(RuntimeError::InvalidTemplate(
                    TemplateError::MissingReasonProfile,
                ))?;
        let program_model =
            config
                .template
                .program_model
                .clone()
                .ok_or(RuntimeError::InvalidTemplate(
                    TemplateError::MissingProgramModel,
                ))?;
        let attach_plan = config
            .registry
            .plan(config.template.fragment_set.iter().map(String::as_str))
            .map_err(RuntimeError::Registry)?;
        let binding_diagnostics = config
            .registry
            .binding_diagnostics(&TemplateBinding {
                template: config.template.clone(),
                fragment_params: config.fragment_params.clone(),
                evidence_overrides: config.evidence_overrides.clone(),
            })
            .map_err(RuntimeError::Registry)?;
        let attach_report = config
            .registry
            .attach_report_with_failure_records(&attach_plan, config.attach_failures.clone());

        Ok(Self {
            template: config.template,
            window_profile,
            reason_profile,
            program_model,
            attach_plan,
            attach_report,
            binding_diagnostics,
            fragment_params: config.fragment_params,
            evidence_overrides: config.evidence_overrides,
            facts: Vec::new(),
            rejected_facts: Vec::new(),
            window: None,
            facts_need_sort: false,
            has_udp_offload: false,
        })
    }

    /// Freeze one complete input batch. Even rejected observations advance the
    /// input clock; online sessions still choose their own cutoff via `freeze`.
    pub fn from_batch(
        config: SessionConfig,
        facts: impl IntoIterator<Item = FactEnvelope>,
    ) -> Result<Self, RuntimeError> {
        let mut session = Self::start(config)?;
        let mut end = None;
        session.ingest_batch(facts.into_iter().inspect(|fact| {
            end = Some(end.map_or(fact.ts, |t: SystemTime| t.max(fact.ts)));
        }));
        session.freeze(end.unwrap_or(SystemTime::UNIX_EPOCH));
        Ok(session)
    }

    /// Admit in arrival order without advancing the window. Collecting an owned
    /// vector into a fresh ledger lets the iterator reuse its backing storage.
    pub fn ingest_batch(&mut self, facts: impl IntoIterator<Item = FactEnvelope>) {
        if self.facts.capacity() != 0 {
            for fact in facts {
                self.ingest(fact);
            }
            return;
        }
        let mut previous = None;
        self.facts = facts
            .into_iter()
            .filter_map(|mut fact| {
                if !self.admit(&mut fact, previous) {
                    return None;
                }
                previous = Some(fact.id);
                Some(fact)
            })
            .collect();
    }

    pub fn ingest(&mut self, mut fact: FactEnvelope) {
        if self.admit(&mut fact, self.facts.last().map(|last| last.id)) {
            self.facts.push(fact);
        }
    }

    fn admit(&mut self, fact: &mut FactEnvelope, previous: Option<FactId>) -> bool {
        if let Err(reason) = self.try_admit(fact, previous) {
            self.rejected_facts.push(RejectedFact::take(fact, reason));
            return false;
        }
        true
    }

    fn try_admit(
        &mut self,
        fact: &mut FactEnvelope,
        previous: Option<FactId>,
    ) -> Result<(), RejectedFactReason> {
        if let FactKind::PacketMeta(packet) = &fact.kind
            && packet
                .udp_offload
                .is_some_and(|segment| !segment.matches_packet(packet))
        {
            return Err(RejectedFactReason::InvalidUdpOffload);
        }
        if !self
            .attach_report
            .fragments_loaded
            .iter()
            .any(|fragment_id| fragment_id == &fact.fragment_id)
        {
            return Err(RejectedFactReason::FragmentNotLoaded);
        }
        if let Some(reason) = self.window.and_then(|window| window.outside(fact.ts)) {
            return Err(reason.into());
        }
        if fact.fragment_id == "sock_lineage_fragment"
            && !self.capture_comm_enabled(&fact.fragment_id)
            && let FactKind::SockLineage(lineage) = &mut fact.kind
        {
            lineage.comm = [0; 16];
        }
        if self.packet_below_min_len(fact) {
            return Err(RejectedFactReason::FilteredByFragmentParam);
        }
        self.has_udp_offload |= crate::ledger::group_key(fact).is_some();
        self.facts_need_sort |= previous.is_some_and(|id| id > fact.id);
        Ok(())
    }

    pub fn freeze(&mut self, end: SystemTime) {
        let window = self.window_profile.at(end);
        self.window = Some(window);
        // Freeze-time rejections are audited in stable ID order, not arrival order.
        self.order_facts();
        self.reject_matching(|fact| window.outside(fact.ts).map(Into::into));
    }

    pub fn flow_snapshots(&self) -> Vec<FlowSnapshot> {
        let prepared = self.export_view();
        build_flow_snapshots(&prepared.as_ref().unwrap_or(self).facts)
    }

    pub fn reasons(&self) -> Vec<ReasonChain> {
        let prepared = self.export_view();
        let session = prepared.as_ref().unwrap_or(self);
        let flows = build_flow_snapshots(&session.facts);
        session.reasons_for(&flows)
    }

    fn reasons_for(&self, flows: &[FlowSnapshot]) -> Vec<ReasonChain> {
        build_reason_chains_indexed(&self.reason_profile, flows, &FactIndex::new(&self.facts))
    }

    pub fn export_bundle(&self) -> ExportBundle {
        self.borrowed_export(None)
    }

    pub fn into_export_bundle(mut self) -> ExportBundle {
        self.prepare_export();
        self.finish_export(None)
    }

    /// Analyze using a stable caller-owned protocol snapshot instead of rediscovery.
    pub fn export_bundle_with_context(&self, context: &RuntimeExportContext) -> ExportBundle {
        self.borrowed_export(Some(context))
    }

    /// Consuming counterpart of `export_bundle_with_context`.
    pub fn into_export_bundle_with_context(
        mut self,
        context: &RuntimeExportContext,
    ) -> ExportBundle {
        self.prepare_export();
        self.finish_export(Some(context))
    }

    fn borrowed_export(&self, context: Option<&RuntimeExportContext>) -> ExportBundle {
        if let Some(view) = self.export_view() {
            return view.finish_export(context);
        }
        let analysis = self.export_analysis(context);
        build_export_bundle(self.cloned_export_state(), analysis)
    }

    fn finish_export(self, context: Option<&RuntimeExportContext>) -> ExportBundle {
        let analysis = self.export_analysis(context);
        build_export_bundle(self.into_export_state(), analysis)
    }

    pub(crate) fn replay_accepted(
        mut self,
        recorded: &ExportBundle,
    ) -> Result<ExportBundle, ExportError> {
        // Replay validated the complete offload groups before admission. Reject
        // any new loss before restoring the recorded rejection ledger.
        self.facts.reserve_exact(recorded.facts.len());
        for mut fact in recorded.facts.iter().cloned() {
            if let Err(reason) = self.try_admit(&mut fact, self.facts.last().map(|last| last.id)) {
                return Err(ExportError::InvalidValue(
                    if crate::ledger::group_key(&fact).is_some() {
                        "UDP offload group rejected during replay".into()
                    } else {
                        format!("accepted fact rejected during replay: {}", reason.label())
                    },
                ));
            }
            self.facts.push(fact);
        }
        self.order_facts();
        self.seed_rejected_facts(recorded.rejected_facts.clone());
        // The original program model is not in the bundle. Its materialized
        // results belong to the recording, not to today's default model.
        let flows = build_flow_snapshots(&self.facts);
        let reasons = self.reasons_for(&flows);
        let analysis = ExportAnalysis {
            attach_failure_summary: recorded.attach_failure_summary.clone(),
            rejected_fact_summary: summarize_rejected_facts(&self.rejected_facts),
            flows,
            reasons,
            program_flows: recorded.program_flows.clone(),
            protocol_ir: recorded.protocol_ir.clone(),
            program_timing: recorded.program_timing.clone(),
            program_findings: recorded.program_findings.clone(),
            module_findings: recorded.module_findings.clone(),
        };
        Ok(build_export_bundle(self.into_export_state(), analysis))
    }

    fn prepare_export(&mut self) {
        self.order_facts();
        self.finalize_offload_groups();
    }

    fn export_view(&self) -> Option<Self> {
        if !self.facts_need_sort {
            return self.offload_export_view();
        }
        let mut view = self.clone();
        view.prepare_export();
        Some(view)
    }

    fn export_analysis(&self, context: Option<&RuntimeExportContext>) -> ExportAnalysis {
        let flows = build_flow_snapshots(&self.facts);
        let fact_index = FactIndex::new(&self.facts);
        let mut program_flows =
            build_program_flows_indexed(&self.program_model, &flows, &fact_index);
        let (protocol_ir, program_timing) = crate::export::infer_protocol_ir(
            &self.program_model,
            &mut program_flows,
            &flows,
            &self.facts,
            context.map(RuntimeExportContext::protocol_summaries),
            self.window.map(|w| w.end),
        );
        let reasons = build_reason_chains_indexed(&self.reason_profile, &flows, &fact_index);
        let program_findings = build_program_findings(
            &self.program_model,
            &self.binding_diagnostics,
            &self.attach_report,
            &self.rejected_facts,
            &program_flows,
        );
        let module_findings = summarize_module_findings(&program_findings);
        let attach_failure_summary = summarize_attach_failures(&self.attach_report);
        let rejected_fact_summary = summarize_rejected_facts(&self.rejected_facts);

        ExportAnalysis {
            attach_failure_summary,
            rejected_fact_summary,
            flows,
            program_flows,
            protocol_ir,
            program_timing,
            program_findings,
            module_findings,
            reasons,
        }
    }

    fn cloned_export_state(&self) -> ExportState {
        ExportState {
            template_id: self.template.id.clone(),
            attach_plan: self.attach_plan.clone(),
            attach_report: self.attach_report.clone(),
            binding_diagnostics: self.binding_diagnostics.clone(),
            window_profile: self.window_profile.clone(),
            reason_profile: self.reason_profile.clone(),
            fragment_params: self.fragment_params.clone(),
            evidence_overrides: self.evidence_overrides.clone(),
            facts: self.facts.clone(),
            rejected_facts: self.rejected_facts.clone(),
        }
    }

    fn into_export_state(self) -> ExportState {
        ExportState {
            template_id: self.template.id,
            attach_plan: self.attach_plan,
            attach_report: self.attach_report,
            binding_diagnostics: self.binding_diagnostics,
            window_profile: self.window_profile,
            reason_profile: self.reason_profile,
            fragment_params: self.fragment_params,
            evidence_overrides: self.evidence_overrides,
            facts: self.facts,
            rejected_facts: self.rejected_facts,
        }
    }

    pub fn seed_rejected_facts(&mut self, rejected_facts: Vec<RejectedFact>) {
        self.rejected_facts = rejected_facts;
    }

    fn order_facts(&mut self) {
        if self.facts_need_sort {
            // A stable sort preserves arrival order for equal IDs.
            self.facts.sort_by_key(|fact| fact.id);
            self.facts_need_sort = false;
        }
    }

    fn reject_matching(
        &mut self,
        reason_for: impl Fn(&FactEnvelope) -> Option<RejectedFactReason>,
    ) {
        self.facts.retain_mut(|fact| {
            let Some(reason) = reason_for(fact) else {
                return true;
            };
            self.rejected_facts.push(RejectedFact::take(fact, reason));
            false
        });
    }

    fn capture_comm_enabled(&self, fragment_id: &str) -> bool {
        self.fragment_params
            .get(fragment_id)
            .and_then(|params| params.get("capture_comm"))
            .map(|value| matches!(value, FragmentParamValue::Bool(true)))
            .unwrap_or(true)
    }

    fn packet_below_min_len(&self, fact: &FactEnvelope) -> bool {
        let FactKind::PacketMeta(packet) = &fact.kind else {
            return false;
        };
        let Some(min_len) = self
            .fragment_params
            .get(&fact.fragment_id)
            .and_then(|params| params.get("min_len"))
            .and_then(|value| match value {
                FragmentParamValue::U64(value) => Some(*value),
                _ => None,
            })
        else {
            return false;
        };
        u64::from(packet.tot_len) < min_len
    }
}

fn build_export_bundle(state: ExportState, analysis: ExportAnalysis) -> ExportBundle {
    let fragment_inventory = state
        .attach_plan
        .fragments
        .iter()
        .map(|fragment| crate::export::FragmentInventoryItem {
            id: fragment.id.clone(),
            version: fragment.version,
        })
        .collect();
    let debug_summary = crate::export::DebugSummary {
        fragments_loaded: state.attach_report.fragments_loaded.len() as u64,
        hookpoints_failed: state.attach_report.hookpoints_failed.len() as u64,
        accepted_facts: state.facts.len() as u64,
        rejected_facts: state.rejected_facts.len() as u64,
        flows: analysis.flows.len() as u64,
        program_flows: analysis.program_flows.len() as u64,
        program_findings: analysis.program_findings.len() as u64,
        module_findings: analysis.module_findings.len() as u64,
        reasons: analysis.reasons.len() as u64,
        degraded: !state.attach_report.hookpoints_failed.is_empty()
            || !state.rejected_facts.is_empty(),
    };
    let reason_profile_id = state.reason_profile.id().into();

    ExportBundle {
        template_id: state.template_id,
        ingest_trust_mode: "unspecified".into(),
        capture: None,
        fragment_inventory,
        attach_plan: state.attach_plan,
        attach_report: state.attach_report,
        binding_diagnostics: state.binding_diagnostics,
        attach_failure_summary: analysis.attach_failure_summary,
        debug_summary,
        window_profile: state.window_profile,
        reason_profile_id,
        reason_profile: state.reason_profile,
        fragment_params: state.fragment_params,
        evidence_overrides: state.evidence_overrides,
        facts: state.facts,
        rejected_facts: state.rejected_facts,
        rejected_fact_summary: analysis.rejected_fact_summary,
        flows: analysis.flows,
        program_flows: analysis.program_flows,
        protocol_ir: analysis.protocol_ir,
        program_timing: analysis.program_timing,
        program_findings: analysis.program_findings,
        module_findings: analysis.module_findings,
        reasons: analysis.reasons,
    }
}
