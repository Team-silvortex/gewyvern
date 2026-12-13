use crate::flow::{ProgramOperation, ProgramStageKind};
use crate::fragment::EvidenceTier;
use crate::ledger::FactKindTag;
use crate::program::{ProgramModel, ProgramNarrative, ProgramPredicate, ProgramRule};
use crate::reason::{
    ReasonProfile,
    ReasonProfile::{HandshakeL1, UdpDatagramL1},
};
use std::collections::BTreeMap;

pub use gewylang_ir::WindowProfile;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Template {
    pub id: String,
    pub fragment_set: Vec<String>,
    pub window_profile: Option<WindowProfile>,
    pub reason_profile: Option<ReasonProfile>,
    pub program_model: Option<ProgramModel>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemplateBinding {
    pub template: Template,
    pub fragment_params: BTreeMap<String, BTreeMap<String, FragmentParamValue>>,
    pub evidence_overrides: BTreeMap<FactKindTag, EvidenceTier>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum FragmentParamValue {
    Bool(bool),
    U64(u64),
    String(String),
}

#[derive(Debug, Eq, PartialEq)]
pub enum TemplateError {
    MissingFragmentSet,
    MissingWindowProfile,
    MissingReasonProfile,
    MissingProgramModel,
    InvalidTiming,
}

impl Template {
    pub fn validate(&self) -> Result<(), TemplateError> {
        if self.fragment_set.is_empty() {
            return Err(TemplateError::MissingFragmentSet);
        }
        let window = self
            .window_profile
            .as_ref()
            .ok_or(TemplateError::MissingWindowProfile)?;
        if self.reason_profile.is_none() {
            return Err(TemplateError::MissingReasonProfile);
        }
        let model = self
            .program_model
            .as_ref()
            .ok_or(TemplateError::MissingProgramModel)?;
        if let Some(ms) = model.timeout_ms
            && (!window.accepts_timeout(ms)
                || model.completion.is_none()
                || model.resolve_completion().is_err())
        {
            return Err(TemplateError::InvalidTiming);
        }
        Ok(())
    }

    pub fn bind(self) -> TemplateBinding {
        TemplateBinding {
            template: self,
            fragment_params: BTreeMap::new(),
            evidence_overrides: BTreeMap::new(),
        }
    }
}

impl TemplateBinding {
    pub fn validate(&self) -> Result<(), TemplateError> {
        self.template.validate()
    }

    pub fn with_fragment_param(
        mut self,
        fragment_id: impl Into<String>,
        key: impl Into<String>,
        value: FragmentParamValue,
    ) -> Self {
        self.fragment_params
            .entry(fragment_id.into())
            .or_default()
            .insert(key.into(), value);
        self
    }

    pub fn with_evidence_tier(mut self, fact_kind: FactKindTag, tier: EvidenceTier) -> Self {
        self.evidence_overrides.insert(fact_kind, tier);
        self
    }
}

pub fn connect_flow_model() -> ProgramModel {
    ProgramModel {
        id: "connect_flow_v1".into(),
        operation: ProgramOperation::ConnectFlow,
        completion: None,
        timeout_ms: None,
        rules: vec![
            ProgramRule {
                predicate: ProgramPredicate::ProcessBound,
                signal: Some(ProgramStageKind::ProcessBound),
                narrative: ProgramNarrative::ProcessBound,
                dedupe: true,
                module: None,
                phase: None,
            },
            ProgramRule {
                predicate: ProgramPredicate::SocketStateObserved {
                    local_port: None,
                    remote_port: None,
                    min_new_state: None,
                },
                signal: Some(ProgramStageKind::SocketStateTransition),
                narrative: ProgramNarrative::None,
                dedupe: false,
                module: None,
                phase: None,
            },
            ProgramRule {
                predicate: ProgramPredicate::RouteResolved,
                signal: Some(ProgramStageKind::RouteResolved),
                narrative: ProgramNarrative::Static(
                    "program resolved a route for this network flow".into(),
                ),
                dedupe: true,
                module: None,
                phase: None,
            },
        ],
    }
}

pub fn datagram_exchange_model() -> ProgramModel {
    ProgramModel {
        id: "datagram_exchange_v1".into(),
        operation: ProgramOperation::DatagramExchange,
        completion: None,
        timeout_ms: None,
        rules: vec![
            ProgramRule {
                predicate: ProgramPredicate::ProcessBound,
                signal: Some(ProgramStageKind::ProcessBound),
                narrative: ProgramNarrative::ProcessBound,
                dedupe: true,
                module: None,
                phase: None,
            },
            ProgramRule {
                predicate: ProgramPredicate::DatagramObserved {
                    l4_proto: 17,
                    dir: None,
                    local_port: None,
                    remote_port: None,
                    min_len: None,
                    first_byte_mask: None,
                    first_byte_value: None,
                    prefix2: None,
                    prefix4: None,
                    byte13_mask: None,
                    byte13_value: None,
                    byte_matches: vec![],
                    byte_sequences: vec![],
                },
                signal: Some(ProgramStageKind::DatagramObserved),
                narrative: ProgramNarrative::Static(
                    "program emitted or received a UDP datagram".into(),
                ),
                dedupe: true,
                module: None,
                phase: None,
            },
            ProgramRule {
                predicate: ProgramPredicate::RouteResolved,
                signal: Some(ProgramStageKind::RouteResolved),
                narrative: ProgramNarrative::Static(
                    "program resolved a route for this network flow".into(),
                ),
                dedupe: true,
                module: None,
                phase: None,
            },
        ],
    }
}

pub fn default_program_model_for_reason_profile(profile: &ReasonProfile) -> ProgramModel {
    match profile {
        ReasonProfile::HandshakeL1 => connect_flow_model(),
        ReasonProfile::UdpDatagramL1 => datagram_exchange_model(),
        ReasonProfile::Declarative(model) => ProgramModel {
            id: format!("{}_program_default", model.id),
            operation: ProgramOperation::Unknown,
            completion: None,
            timeout_ms: None,
            rules: Vec::new(),
        },
    }
}

pub fn default_5s_window() -> WindowProfile {
    WindowProfile {
        id: "default_5s".into(),
        duration_ms: 5_000,
        lateness_ms: 200,
    }
}

pub fn handshake_debug_template() -> Template {
    Template {
        id: "handshake_debug".into(),
        fragment_set: vec![
            "tcp_state_fragment".into(),
            "tcp_packet_meta_fragment".into(),
            "route_meta_fragment".into(),
        ],
        window_profile: Some(default_5s_window()),
        reason_profile: Some(HandshakeL1),
        program_model: Some(connect_flow_model()),
    }
}

pub fn udp_debug_template() -> Template {
    Template {
        id: "udp_debug".into(),
        fragment_set: vec![
            "udp_packet_meta_fragment".into(),
            "route_meta_fragment".into(),
        ],
        window_profile: Some(default_5s_window()),
        reason_profile: Some(UdpDatagramL1),
        program_model: Some(datagram_exchange_model()),
    }
}

pub fn udp_process_debug_template() -> Template {
    Template {
        id: "udp_process_debug".into(),
        fragment_set: vec![
            "udp_packet_meta_fragment".into(),
            "route_meta_fragment".into(),
            "sock_lineage_fragment".into(),
        ],
        window_profile: Some(default_5s_window()),
        reason_profile: Some(UdpDatagramL1),
        program_model: Some(datagram_exchange_model()),
    }
}
