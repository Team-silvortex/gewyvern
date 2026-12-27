use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::runtime_events::{
    EVENT_API_CLIENT_ACCEPT_FAILED, EVENT_API_CLIENT_OVERLOAD_REJECTED,
    EVENT_API_LISTENER_BIND_FAILED,
};
use crate::runtime_logging::{log_error_event, log_warn_event};
use gewyvern::protocol_profiles::ProtocolSurfaceSummary;

mod anomaly_flow_view;
mod anomaly_phase_hints;
mod capture;
mod certificate_inventory;
mod certificate_policy;
mod certificate_state;
mod debug_session;
mod debugger_console;
mod deployment;
mod json;
mod persistence;
mod protocol_catalog;
mod resilience_status;
mod routing;
mod runtime_capability_digest;
mod runtime_cluster_attention;
mod runtime_cluster_overview;
mod service;
mod training_manifest;

pub(crate) use self::capture::PublishedCapture;
use self::deployment::ApiDeploymentStore;
pub(crate) use self::persistence::persist_latest_snapshot;
use self::routing::handle_api_client;
pub use self::service::{
    ApiService, start_api_service, start_api_service_with_admin_token, start_tls_api_service,
};
pub(crate) use self::training_manifest::training_sample_id;

pub type ApiState = Arc<Mutex<Arc<ApiSnapshot>>>;
type ApiDeploymentState = Arc<Mutex<ApiDeploymentStore>>;

fn lock_api_snapshot(state: &ApiState) -> std::sync::MutexGuard<'_, Arc<ApiSnapshot>> {
    match state.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            let guard = poisoned.into_inner();
            state.clear_poison();
            guard
        }
    }
}

const API_CLIENT_READ_TIMEOUT: Duration = Duration::from_secs(3);
const API_CLIENT_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const API_MAX_CONCURRENT_CLIENTS: usize = 128;
const API_MAX_RESPONSE_BODY_BYTES: usize = 512 * 1024;
const API_VERSION: &str = env!("CARGO_PKG_VERSION");
const API_ADMIN_TOKEN_ENV: &str = "GEWY_API_ADMIN_TOKEN";
const API_ADMIN_TOKEN_MIN_LENGTH: usize = 32;
const API_ADMIN_TOKEN_MAX_LENGTH: usize = 256;
const API_ADMIN_TOKEN_HEADER: &str = "X-Gewyvern-Admin-Token";
const API_ENDPOINTS_JSON: &str = "[\"/health\",\"/v1/capabilities\",\"/v1/runtime/resilience.json\",\"/v1/runtime/certificates.json\",\"/v1/runtime/certificate-policy.json\",\"/v1/runtime/certificate-state.json\",\"/v1/protocols\",\"/v1/protocols/<protocol>\",\"/v1/protocols/<protocol>/entries/<entry>/surface.json\",\"/v1/protocol-clusters\",\"/v1/protocol-clusters/<cluster>\",\"/v1/latest/meta\",\"/v1/latest/runtime-capability-digest.json\",\"/v1/latest/runtime-cluster-overview.json\",\"/v1/latest/runtime-cluster-attention.json\",\"/v1/latest/runtime-cluster-attention-reasons.json\",\"/v1/latest/runtime-cluster-attention-summary.json\",\"/v1/latest/debugger-console.json\",\"/v1/latest/debug-session.json\",\"/v1/latest/targets\",\"/v1/latest/summary.txt\",\"/v1/latest/summary.json\",\"/v1/latest/findings.json\",\"/v1/latest/analysis.json\",\"/v1/latest/training-example.json\",\"/v1/latest/training-dataset.json\",\"/v1/latest/export.json\",\"/v1/latest/report.json\",\"/v1/latest/report.html\",\"/v1/latest/targets/<name>/summary.txt\",\"/v1/latest/targets/<name>/summary.json\",\"/v1/latest/targets/<name>/findings.json\",\"/v1/latest/targets/<name>/analysis.json\",\"/v1/latest/targets/<name>/anomaly-flow.json\",\"/v1/latest/targets/<name>/training-example.json\",\"/v1/latest/targets/<name>/training-dataset.json\",\"/v1/latest/targets/<name>/export.json\",\"/v1/latest/targets/<name>/report.json\",\"/v1/latest/targets/<name>/report.html\",\"/v1/latest/targets/<name>/protocol-surface.json\",\"/v1/latest/targets/<name>/protocol-reading.json\",\"/v1/latest/targets/<name>/debug-session.json\"]";

#[derive(Clone, Debug, Default)]
pub struct ApiAccessPolicy {
    pub allow_remote_bind: bool,
    pub admin_token: Option<String>,
    pub require_token: bool,
}

impl ApiAccessPolicy {
    pub fn from_env(allow_remote_bind: bool) -> Self {
        Self {
            allow_remote_bind,
            admin_token: std::env::var(API_ADMIN_TOKEN_ENV)
                .ok()
                .and_then(|value| normalize_api_admin_token(&value)),
            require_token: false,
        }
    }
}

pub(crate) fn normalize_api_admin_token(raw: &str) -> Option<String> {
    let value = raw.trim();
    if !(API_ADMIN_TOKEN_MIN_LENGTH..=API_ADMIN_TOKEN_MAX_LENGTH).contains(&value.len()) {
        return None;
    }
    if value.chars().any(char::is_whitespace) || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_string())
}

pub(crate) fn api_client_is_loopback(address: IpAddr) -> bool {
    address.is_loopback()
}

#[derive(Clone, Debug, Default)]
pub struct ApiSnapshot {
    pub capture: Option<PublishedCapture>,
    pub updated_unix_ms: u128,
    pub kind: String,
    pub name: Option<String>,
    pub target_count: Option<usize>,
    pub target_names: Vec<String>,
    pub primary_module_family: Option<String>,
    pub evidence_posture: Option<String>,
    pub automation_outcome: Option<String>,
    pub summary_text: Option<String>,
    pub summary_json: Option<String>,
    pub findings_json: Option<String>,
    pub analysis_json: Option<String>,
    pub training_example_json: Option<String>,
    pub has_external_sidecar_context: bool,
    pub has_external_evidence_chain_enrichment: bool,
    pub has_external_diagnostic_opinion: bool,
    pub has_external_capability_profile: bool,
    pub external_capability_status: Option<String>,
    pub external_hint_status: Option<String>,
    pub external_context_status: Option<String>,
    pub external_sidecar_trust_level: Option<String>,
    pub external_sidecar_consumption_mode: Option<String>,
    pub export_json: Option<String>,
    pub report_json: Option<String>,
    pub report_html: Option<String>,
    pub target_snapshots: HashMap<String, ApiTargetSnapshot>,
}

#[derive(Clone, Debug, Default)]
pub struct ApiTargetSnapshot {
    pub primary_module_family: Option<String>,
    pub evidence_posture: Option<String>,
    pub automation_outcome: Option<String>,
    pub summary_text: String,
    pub summary_json: String,
    pub findings_json: String,
    pub analysis_json: String,
    pub training_example_json: String,
    pub protocol_surface_json: Option<String>,
    pub protocol_surface: Option<ProtocolSurfaceSummary>,
    pub has_external_sidecar_context: bool,
    pub has_external_evidence_chain_enrichment: bool,
    pub has_external_diagnostic_opinion: bool,
    pub has_external_capability_profile: bool,
    pub external_capability_status: Option<String>,
    pub external_hint_status: Option<String>,
    pub external_context_status: Option<String>,
    pub external_sidecar_trust_level: Option<String>,
    pub external_sidecar_consumption_mode: Option<String>,
    pub export_json: String,
    pub report_json: String,
    pub report_html: String,
}

#[derive(Clone, Debug)]
pub struct ApiRenderedTarget {
    pub name: String,
    pub primary_module_family: String,
    pub evidence_posture: String,
    pub automation_outcome: String,
    pub summary_text: String,
    pub summary_json: String,
    pub findings_json: String,
    pub analysis_json: String,
    pub training_example_json: String,
    pub has_external_sidecar_context: bool,
    pub has_external_evidence_chain_enrichment: bool,
    pub has_external_diagnostic_opinion: bool,
    pub has_external_capability_profile: bool,
    pub external_capability_status: Option<String>,
    pub external_hint_status: Option<String>,
    pub external_context_status: Option<String>,
    pub external_sidecar_trust_level: Option<String>,
    pub external_sidecar_consumption_mode: Option<String>,
    pub export_json: String,
    pub report_json: String,
    pub report_html: String,
}

impl ApiRenderedTarget {
    fn into_snapshot_with_protocol_surface(
        self,
        protocol_surface: Option<ProtocolSurfaceSummary>,
    ) -> ApiTargetSnapshot {
        let protocol_surface_json = protocol_surface
            .as_ref()
            .map(protocol_catalog::api_protocol_surface_json);
        ApiTargetSnapshot {
            primary_module_family: Some(self.primary_module_family),
            evidence_posture: Some(self.evidence_posture),
            automation_outcome: Some(self.automation_outcome),
            summary_text: self.summary_text,
            summary_json: self.summary_json,
            findings_json: self.findings_json,
            analysis_json: self.analysis_json,
            training_example_json: self.training_example_json,
            protocol_surface_json,
            protocol_surface,
            has_external_sidecar_context: self.has_external_sidecar_context,
            has_external_evidence_chain_enrichment: self.has_external_evidence_chain_enrichment,
            has_external_diagnostic_opinion: self.has_external_diagnostic_opinion,
            has_external_capability_profile: self.has_external_capability_profile,
            external_capability_status: self.external_capability_status,
            external_hint_status: self.external_hint_status,
            external_context_status: self.external_context_status,
            external_sidecar_trust_level: self.external_sidecar_trust_level,
            external_sidecar_consumption_mode: self.external_sidecar_consumption_mode,
            export_json: self.export_json,
            report_json: self.report_json,
            report_html: self.report_html,
        }
    }
}

#[cfg(test)]
pub(crate) fn api_snapshot_meta_json(snapshot: &ApiSnapshot) -> String {
    json::api_snapshot_meta_json(snapshot)
}

#[cfg(test)]
pub(crate) fn api_response_for_request<'a>(
    path: &str,
    snapshot: &'a ApiSnapshot,
) -> (u16, &'static str, std::borrow::Cow<'a, str>) {
    routing::api_response_for_request(path, snapshot)
}

#[cfg(test)]
pub(crate) fn persist_api_snapshot(state: &ApiState) -> Result<(), String> {
    let snapshot = {
        let guard = lock_api_snapshot(state);
        guard.clone()
    };
    persist_latest_snapshot(&snapshot)
}

/// Return the writer's own immutable view; a later publication may already
/// be visible by the time persistence starts.
fn publish_snapshot(state: &ApiState, build: impl FnOnce(u128) -> ApiSnapshot) -> Arc<ApiSnapshot> {
    let mut guard = lock_api_snapshot(state);
    let snapshot = Arc::new(build(current_unix_ms()));
    let previous = std::mem::replace(&mut *guard, Arc::clone(&snapshot));
    drop(guard);
    // Releasing an old report tree can be expensive. Do it outside the lock.
    drop(previous);
    snapshot
}

pub(crate) fn render_runtime_certificate_state_json() -> String {
    certificate_state::api_runtime_certificate_state_json()
}

#[cfg(test)]
pub fn update_api_snapshot_for_single(state: &ApiState, rendered: ApiRenderedTarget) {
    let protocol_surface = protocol_catalog::api_protocol_surface_for_target(&rendered.name);
    update_api_snapshot_for_single_with_protocol_surface(state, rendered, protocol_surface, None);
}

pub(crate) fn update_api_snapshot_for_single_with_protocol_surface(
    state: &ApiState,
    rendered: ApiRenderedTarget,
    protocol_surface: Option<ProtocolSurfaceSummary>,
    capture: Option<PublishedCapture>,
) -> Arc<ApiSnapshot> {
    let target_name = rendered.name.clone();
    let has_external_sidecar_context = rendered.has_external_sidecar_context;
    let has_external_evidence_chain_enrichment = rendered.has_external_evidence_chain_enrichment;
    let has_external_diagnostic_opinion = rendered.has_external_diagnostic_opinion;
    let has_external_capability_profile = rendered.has_external_capability_profile;
    let external_capability_status = rendered.external_capability_status.clone();
    let external_hint_status = rendered.external_hint_status.clone();
    let external_context_status = rendered.external_context_status.clone();
    let external_sidecar_trust_level = rendered.external_sidecar_trust_level.clone();
    let external_sidecar_consumption_mode = rendered.external_sidecar_consumption_mode.clone();
    let target_snapshot = rendered
        .clone()
        .into_snapshot_with_protocol_surface(protocol_surface);
    let mut target_snapshots = HashMap::new();
    target_snapshots.insert(target_name.clone(), target_snapshot);
    publish_snapshot(state, |updated_unix_ms| ApiSnapshot {
        updated_unix_ms,
        kind: "single".into(),
        capture,
        name: Some(target_name.clone()),
        target_count: Some(1),
        target_names: vec![target_name],
        primary_module_family: Some(rendered.primary_module_family),
        evidence_posture: Some(rendered.evidence_posture),
        automation_outcome: Some(rendered.automation_outcome),
        summary_text: Some(rendered.summary_text),
        summary_json: Some(rendered.summary_json),
        findings_json: Some(rendered.findings_json),
        analysis_json: Some(rendered.analysis_json),
        training_example_json: Some(rendered.training_example_json),
        has_external_sidecar_context,
        has_external_evidence_chain_enrichment,
        has_external_diagnostic_opinion,
        has_external_capability_profile,
        external_capability_status,
        external_hint_status,
        external_context_status,
        external_sidecar_trust_level,
        external_sidecar_consumption_mode,
        export_json: Some(rendered.export_json),
        report_json: Some(rendered.report_json),
        report_html: Some(rendered.report_html),
        target_snapshots,
    })
}

// Preserve the stable scan publication boundary used by CLI and validation callers.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub fn update_api_snapshot_for_scan(
    state: &ApiState,
    targets: Vec<ApiRenderedTarget>,
    summary_text: String,
    summary_json: String,
    analysis_json: String,
    training_example_json: String,
    report_json: String,
    report_html: String,
) {
    let protocol_surfaces = protocol_catalog::api_protocol_surfaces_for_targets(
        targets.iter().map(|target| target.name.as_str()),
    );
    update_api_snapshot_for_scan_with_protocol_surfaces(
        state,
        targets,
        protocol_surfaces,
        summary_text,
        summary_json,
        analysis_json,
        training_example_json,
        report_json,
        report_html,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn update_api_snapshot_for_scan_with_protocol_surfaces(
    state: &ApiState,
    targets: Vec<ApiRenderedTarget>,
    protocol_surfaces: Vec<Option<ProtocolSurfaceSummary>>,
    summary_text: String,
    summary_json: String,
    analysis_json: String,
    training_example_json: String,
    report_json: String,
    report_html: String,
) -> Arc<ApiSnapshot> {
    debug_assert_eq!(targets.len(), protocol_surfaces.len());
    let rollup = scan_rollup_profile(&targets);
    let mut target_snapshots = HashMap::new();
    let mut target_names = Vec::with_capacity(targets.len());
    let mut has_external_sidecar_context = false;
    let mut has_external_evidence_chain_enrichment = false;
    let mut has_external_diagnostic_opinion = false;
    let mut has_external_capability_profile = false;
    let mut external_capability_status = None;
    let mut external_hint_status = None;
    let mut external_context_status = None;
    let mut external_sidecar_trust_level = None;
    let mut external_sidecar_consumption_mode = None;
    let mut protocol_surfaces = protocol_surfaces.into_iter();
    for rendered in targets {
        has_external_sidecar_context |= rendered.has_external_sidecar_context;
        has_external_evidence_chain_enrichment |= rendered.has_external_evidence_chain_enrichment;
        has_external_diagnostic_opinion |= rendered.has_external_diagnostic_opinion;
        has_external_capability_profile |= rendered.has_external_capability_profile;
        if external_capability_status.is_none() {
            external_capability_status = rendered.external_capability_status.clone();
        }
        if external_hint_status.is_none() {
            external_hint_status = rendered.external_hint_status.clone();
        }
        if external_context_status.is_none() {
            external_context_status = rendered.external_context_status.clone();
        }
        if external_sidecar_trust_level.is_none() {
            external_sidecar_trust_level = rendered.external_sidecar_trust_level.clone();
        }
        if external_sidecar_consumption_mode.is_none() {
            external_sidecar_consumption_mode = rendered.external_sidecar_consumption_mode.clone();
        }
        target_names.push(rendered.name.clone());
        let protocol_surface = protocol_surfaces
            .next()
            .unwrap_or_else(|| protocol_catalog::api_protocol_surface_for_target(&rendered.name));
        target_snapshots.insert(
            rendered.name.clone(),
            rendered.into_snapshot_with_protocol_surface(protocol_surface),
        );
    }
    publish_snapshot(state, |updated_unix_ms| ApiSnapshot {
        updated_unix_ms,
        kind: "scan".into(),
        capture: None,
        name: None,
        target_count: Some(target_names.len()),
        target_names,
        primary_module_family: rollup.primary_module_family,
        evidence_posture: rollup.evidence_posture,
        automation_outcome: rollup.automation_outcome,
        summary_text: Some(summary_text),
        summary_json: Some(summary_json),
        analysis_json: Some(analysis_json),
        training_example_json: Some(training_example_json),
        has_external_sidecar_context,
        has_external_evidence_chain_enrichment,
        has_external_diagnostic_opinion,
        has_external_capability_profile,
        external_capability_status,
        external_hint_status,
        external_context_status,
        external_sidecar_trust_level,
        external_sidecar_consumption_mode,
        findings_json: None,
        export_json: None,
        report_json: Some(report_json),
        report_html: Some(report_html),
        target_snapshots,
    })
}

#[derive(Default)]
struct ScanRollupProfile {
    primary_module_family: Option<String>,
    evidence_posture: Option<String>,
    automation_outcome: Option<String>,
}

fn scan_rollup_profile(targets: &[ApiRenderedTarget]) -> ScanRollupProfile {
    let automation_outcome = scan_rollup_bucket(targets, |target| &target.automation_outcome);
    let evidence_posture = scan_rollup_bucket(targets, |target| &target.evidence_posture);
    let focus_rank = targets
        .iter()
        .map(|target| automation_outcome_rank(&target.automation_outcome))
        .min();
    let primary_module_family = focus_rank.and_then(|rank| {
        let focus_targets = targets
            .iter()
            .filter(|target| automation_outcome_rank(&target.automation_outcome) == rank)
            .collect::<Vec<_>>();
        scan_rollup_bucket_from_refs(&focus_targets, |target| &target.primary_module_family)
            .or_else(|| scan_rollup_bucket(targets, |target| &target.primary_module_family))
    });
    ScanRollupProfile {
        primary_module_family,
        evidence_posture,
        automation_outcome,
    }
}

fn scan_rollup_bucket(
    targets: &[ApiRenderedTarget],
    value: impl Fn(&ApiRenderedTarget) -> &str,
) -> Option<String> {
    let refs = targets.iter().collect::<Vec<_>>();
    scan_rollup_bucket_from_refs(&refs, value)
}

fn scan_rollup_bucket_from_refs(
    targets: &[&ApiRenderedTarget],
    value: impl Fn(&ApiRenderedTarget) -> &str,
) -> Option<String> {
    let mut counts = HashMap::<&str, usize>::new();
    for target in targets {
        *counts.entry(value(target)).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .max_by(|(left, left_count), (right, right_count)| {
            left_count
                .cmp(right_count)
                .then_with(|| {
                    rollup_bucket_rank(left)
                        .cmp(&rollup_bucket_rank(right))
                        .reverse()
                })
                .then_with(|| right.cmp(left))
        })
        .map(|(value, _)| value.to_string())
}

fn rollup_bucket_rank(value: &str) -> usize {
    automation_outcome_priority(value)
        .or_else(|| evidence_posture_priority(value))
        .unwrap_or(usize::MAX / 2)
}

fn automation_outcome_rank(value: &str) -> usize {
    automation_outcome_priority(value).unwrap_or(usize::MAX)
}

fn automation_outcome_priority(value: &str) -> Option<usize> {
    match value {
        "targeted_escalation" => Some(0),
        "collect_more_evidence" => Some(1),
        "multi_hypothesis" => Some(2),
        "manual_review" => Some(3),
        "advisory_only" => Some(4),
        _ => None,
    }
}

fn evidence_posture_priority(value: &str) -> Option<usize> {
    match value {
        "direct_protocol_signal" => Some(0),
        "missing_transition" => Some(1),
        "ambiguous_multi_hypothesis" => Some(2),
        "heuristic_summary" => Some(3),
        "unverified_ingest" => Some(4),
        _ => None,
    }
}

fn current_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishing_a_new_report_does_not_redirect_a_pending_archive() {
        let state = ApiState::default();
        let publish = |kind: &str| {
            publish_snapshot(&state, |updated_unix_ms| ApiSnapshot {
                updated_unix_ms,
                kind: kind.into(),
                ..ApiSnapshot::default()
            })
        };
        let pending = publish("single");
        let later = publish("scan");
        assert_eq!(pending.kind, "single");
        assert_eq!(later.kind, "scan");
        assert!(Arc::ptr_eq(&later, &lock_api_snapshot(&state)));
        assert!(!Arc::ptr_eq(&pending, &later));
    }

    #[test]
    fn api_snapshot_lock_recovers_after_a_writer_panics() {
        let state = Arc::new(Mutex::new(Arc::new(ApiSnapshot::default())));
        let poisoned = Arc::clone(&state);
        assert!(
            std::thread::spawn(move || {
                let _guard = poisoned.lock().unwrap();
                panic!("poison the API snapshot lock");
            })
            .join()
            .is_err()
        );

        let mut guard = lock_api_snapshot(&state);
        *guard = Arc::new(ApiSnapshot {
            kind: "recovered".into(),
            ..ApiSnapshot::default()
        });
        assert_eq!(guard.kind, "recovered");
        drop(guard);
        assert!(!state.is_poisoned());
    }

    #[test]
    fn normalize_api_admin_token_rejects_too_short_and_too_long_values() {
        assert_eq!(
            normalize_api_admin_token("a".repeat(31).as_str()),
            None,
            "short tokens should be rejected"
        );
        assert_eq!(
            normalize_api_admin_token("b".repeat(257).as_str()),
            None,
            "long tokens should be rejected"
        );
    }

    #[test]
    fn normalize_api_admin_token_rejects_whitespace_and_control_characters() {
        assert_eq!(
            normalize_api_admin_token("  runtime-api-token-abcdefghijklmnopqrstuvwxyz \u{0007} "),
            None,
            "control characters should be rejected"
        );
        assert_eq!(
            normalize_api_admin_token("   "),
            None,
            "whitespace-only tokens should be rejected"
        );
    }

    #[test]
    fn normalize_api_admin_token_accepts_trimmed_valid_tokens() {
        assert_eq!(
            normalize_api_admin_token("  runtime-api-token-abcdefghijklmnopqrstuvwxyz  ")
                .as_deref(),
            Some("runtime-api-token-abcdefghijklmnopqrstuvwxyz")
        );
        assert_eq!(
            normalize_api_admin_token("runtime-api-token-abcdefghijklmnopqrstuvwxyz").as_deref(),
            Some("runtime-api-token-abcdefghijklmnopqrstuvwxyz")
        );
    }

    #[test]
    fn scan_rollup_profile_prefers_attention_first_spine() {
        let targets = vec![
            ApiRenderedTarget {
                name: "target-a".into(),
                primary_module_family: "database".into(),
                evidence_posture: "heuristic_summary".into(),
                automation_outcome: "manual_review".into(),
                summary_text: String::new(),
                summary_json: String::new(),
                findings_json: String::new(),
                analysis_json: String::new(),
                training_example_json: String::new(),
                has_external_sidecar_context: false,
                has_external_evidence_chain_enrichment: false,
                has_external_diagnostic_opinion: false,
                has_external_capability_profile: false,
                external_capability_status: None,
                external_hint_status: None,
                external_context_status: None,
                external_sidecar_trust_level: None,
                external_sidecar_consumption_mode: None,
                export_json: String::new(),
                report_json: String::new(),
                report_html: String::new(),
            },
            ApiRenderedTarget {
                name: "target-b".into(),
                primary_module_family: "request-response".into(),
                evidence_posture: "missing_transition".into(),
                automation_outcome: "collect_more_evidence".into(),
                summary_text: String::new(),
                summary_json: String::new(),
                findings_json: String::new(),
                analysis_json: String::new(),
                training_example_json: String::new(),
                has_external_sidecar_context: false,
                has_external_evidence_chain_enrichment: false,
                has_external_diagnostic_opinion: false,
                has_external_capability_profile: false,
                external_capability_status: None,
                external_hint_status: None,
                external_context_status: None,
                external_sidecar_trust_level: None,
                external_sidecar_consumption_mode: None,
                export_json: String::new(),
                report_json: String::new(),
                report_html: String::new(),
            },
            ApiRenderedTarget {
                name: "target-c".into(),
                primary_module_family: "request-response".into(),
                evidence_posture: "direct_protocol_signal".into(),
                automation_outcome: "targeted_escalation".into(),
                summary_text: String::new(),
                summary_json: String::new(),
                findings_json: String::new(),
                analysis_json: String::new(),
                training_example_json: String::new(),
                has_external_sidecar_context: false,
                has_external_evidence_chain_enrichment: false,
                has_external_diagnostic_opinion: false,
                has_external_capability_profile: false,
                external_capability_status: None,
                external_hint_status: None,
                external_context_status: None,
                external_sidecar_trust_level: None,
                external_sidecar_consumption_mode: None,
                export_json: String::new(),
                report_json: String::new(),
                report_html: String::new(),
            },
        ];

        let rollup = scan_rollup_profile(&targets);
        assert_eq!(
            rollup.primary_module_family.as_deref(),
            Some("request-response")
        );
        assert_eq!(
            rollup.evidence_posture.as_deref(),
            Some("direct_protocol_signal")
        );
        assert_eq!(
            rollup.automation_outcome.as_deref(),
            Some("targeted_escalation")
        );
    }
}
