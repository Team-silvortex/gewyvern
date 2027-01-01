use leserpent_domain::RuntimeId;
use leserpent_protocol::compatibility_v1::{
    LegacyOrchestraEvent, LegacyOrchestraRun, LegacyOrchestraStep,
};
use leserpent_protocol::{
    OrchestraPlan, OrchestraPlanCatalogRequest, OrchestraPlanCatalogResponse,
    OrchestraSessionHandoffRequest, OrchestraSessionReceiptResponse,
};
use leserpent_runtime::{ControlRuntime, ControlSession};
use ring::digest;

use super::OrchestraAuthorityError as Error;

const APPROVAL_NOTE: &str = "guided session handoff";

pub(crate) enum ReplayPolicy {
    CurrentReview,
    Compatibility,
}

pub(crate) struct Handoff {
    pub(crate) session: ControlSession,
    pub(crate) run: LegacyOrchestraRun,
    pub(crate) replayed: bool,
}

pub(crate) fn handoff(
    runtime: &mut ControlRuntime,
    request: OrchestraSessionHandoffRequest,
) -> Result<OrchestraSessionReceiptResponse, Error> {
    let caller = OrchestraPlanCatalogRequest {
        principal: request.principal,
        capabilities: request.capabilities,
        runtime_id: request.runtime_id,
    };
    let catalog = super::plan_catalog(runtime, &caller)?;
    let plan = session_plan(&catalog)?;
    super::require_control_id(request.command_id.as_str())?;
    if request.pipeline_kind != "diagnostic" || request.expected_revision.0 == 0 {
        return Err(Error::InvalidCommand);
    }
    if catalog.runtime_revision != request.expected_revision
        || plan.revision != request.expected_plan_revision
    {
        return Err(Error::PlanRevisionChanged);
    }
    if plan.execution_mode != "guided"
        || plan.approval_mode != "operator_confirmation"
        || plan.execution_readiness != "review_first"
        || !plan.required_capabilities.is_empty()
    {
        return Err(Error::PlanNotExecutable);
    }
    super::validate_approval(
        plan,
        request.confirmed,
        Some(&caller.principal.id),
        Some(APPROVAL_NOTE),
    )?;
    let Handoff {
        session,
        run,
        replayed,
    } = commit(
        runtime,
        &catalog.runtime_id,
        plan,
        request.command_id.as_str(),
        &request.pipeline_kind,
        &caller.principal.id,
        ReplayPolicy::CurrentReview,
    )?;
    Ok(OrchestraSessionReceiptResponse {
        command_id: request.command_id,
        runtime_id: session.runtime_id,
        runtime_revision: catalog.runtime_revision,
        plan_revision: plan.revision.clone(),
        session_id: session.session_id,
        run_id: run.run_id,
        pipeline_kind: session.pipeline_kind,
        requested_by: session.requested_by,
        status: session.status,
        outcome: run.outcome,
        replayed,
    })
}

pub(crate) fn session_plan(
    catalog: &OrchestraPlanCatalogResponse,
) -> Result<&OrchestraPlan, Error> {
    catalog
        .plans
        .iter()
        .find(|plan| plan.plan_id == "session_preparation")
        .ok_or(Error::InvalidPersistedState)
}

pub(crate) fn commit(
    runtime: &mut ControlRuntime,
    runtime_id: &RuntimeId,
    plan: &OrchestraPlan,
    request_id: &str,
    pipeline_kind: &str,
    requested_by: &str,
    policy: ReplayPolicy,
) -> Result<Handoff, Error> {
    let session_id = deterministic_identity("session", request_id, runtime_id);
    let run_id = deterministic_identity("orun-session", request_id, runtime_id);
    let existing = super::load_runs(runtime, Some(runtime_id.as_str()))?
        .into_iter()
        .find(|run| run.request_id.as_deref() == Some(request_id));
    if let Some(run) = &existing {
        if run.run_id != run_id
            || run.runtime_id != runtime_id.as_str()
            || run.plan_id != plan.plan_id
            || run.outcome != "ok"
        {
            return Err(Error::RequestConflict);
        }
        if matches!(policy, ReplayPolicy::CurrentReview)
            && (run.plan_revision.as_deref() != Some(plan.revision.as_str())
                || run.approved_by.as_deref() != Some(requested_by)
                || run.approval_note.as_deref() != Some(APPROVAL_NOTE))
        {
            return Err(Error::RequestConflict);
        }
        if runtime
            .control_session(&session_id)
            .map_err(super::history_error)?
            .is_none()
        {
            return Err(Error::InvalidPersistedState);
        }
    }

    let created = runtime
        .create_control_session(
            request_id,
            &session_id,
            runtime_id,
            pipeline_kind,
            requested_by,
            Vec::new(),
        )
        .map_err(super::history_error)?;
    let session = created.session;
    if matches!(policy, ReplayPolicy::CurrentReview) && session.status != "running" {
        return Err(Error::RequestConflict);
    }
    if let Some(run) = existing {
        if !created.replayed {
            return Err(Error::InvalidPersistedState);
        }
        return Ok(Handoff {
            session,
            run,
            replayed: true,
        });
    }
    // Without the original run we cannot prove which plan revision was approved.
    if created.replayed && matches!(policy, ReplayPolicy::CurrentReview) {
        return Err(Error::InvalidPersistedState);
    }

    let recorded_at = super::timestamp_after(None)?;
    let run = LegacyOrchestraRun {
        run_id: run_id.clone(),
        runtime_id: runtime_id.as_str().to_string(),
        plan_id: plan.plan_id.clone(),
        outcome: "ok".into(),
        executed_at: recorded_at.clone(),
        steps: vec![LegacyOrchestraStep {
            step: "create_session".into(),
            outcome: "ok".into(),
            summary: format!(
                "session {} created for pipeline {}",
                session.session_id, session.pipeline_kind
            ),
        }],
        completed_at: Some(recorded_at.clone()),
        attempt: 1,
        retried_from_run_id: None,
        approved_by: Some(requested_by.to_string()),
        approval_note: Some(APPROVAL_NOTE.into()),
        plan_revision: Some(plan.revision.clone()),
        request_id: Some(request_id.to_owned()),
    };
    let event = LegacyOrchestraEvent {
        event_id: 0,
        run_id: run_id.clone(),
        runtime_id: runtime_id.as_str().to_string(),
        event_type: "session_handoff".into(),
        from_outcome: None,
        to_outcome: "ok".into(),
        summary: format!("session {} created", session.session_id),
        recorded_at: recorded_at.clone(),
    };
    let run_bytes = serde_json::to_vec(&run).map_err(|_| Error::InvalidPersistedState)?;
    let event_bytes = serde_json::to_vec(&event).map_err(|_| Error::InvalidPersistedState)?;
    let stored = runtime
        .persist_orchestra_run_event(
            &run_id,
            runtime_id.as_str(),
            Some(request_id),
            "session_handoff",
            None,
            "ok",
            "ok",
            &recorded_at,
            &run_bytes,
            &event_bytes,
        )
        .map_err(super::history_error)?;
    if matches!(policy, ReplayPolicy::CurrentReview)
        && (stored.run != run_bytes || stored.event != event_bytes || stored.event_count != 1)
    {
        return Err(Error::InvalidPersistedState);
    }
    Ok(Handoff {
        session,
        run,
        replayed: created.replayed,
    })
}

fn deterministic_identity(prefix: &str, request_id: &str, runtime_id: &RuntimeId) -> String {
    let input = format!("{prefix}\0{request_id}\0{}", runtime_id.as_str());
    let digest = digest::digest(&digest::SHA256, input.as_bytes());
    let mut encoded = String::with_capacity(32);
    for byte in digest.as_ref().iter().take(16) {
        use std::fmt::Write as _;
        let _ = write!(&mut encoded, "{byte:02x}");
    }
    format!("{prefix}-{encoded}")
}
