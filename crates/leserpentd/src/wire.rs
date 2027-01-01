use leserpent_domain::bootstrap::{
    CAPABILITY_HOST_BOOTSTRAP, DaemonSessionProof, DeploymentBootstrapCheckpoint,
};
use leserpent_domain::{
    CAPABILITY_ORCHESTRA_WRITE, CAPABILITY_RUNTIME_DEPLOY, CAPABILITY_RUNTIME_READ,
    CAPABILITY_RUNTIME_REFRESH, CAPABILITY_RUNTIME_UNREGISTER, Command, CommandPlan,
    IdempotencyKey, PlannedOperation, Query,
};
use leserpent_protocol::{
    AuthorityWriterClaimResponse, AuthorityWriterFence, CAPABILITY_AUTHORITY_WRITER,
    DeploymentReceiptResponse, DeploymentReceiptStatus, EffectQueueHealth, HealthResponse,
    OrchestraDeleteReceiptResponse, OrchestraDeleteReplayAdmissionPressure,
    OrchestraDeleteReplayAdmissionState, OrchestraDeleteReplayHorizonResponse,
    OrchestraDeleteReplayOperatorAction, OrchestraDeleteResponse, OrchestraHistoryResponse,
    OrchestraPersistenceResponse, PROTOCOL_SCHEMA_VERSION, ProtocolError, ProtocolRequest,
    ProtocolResponse, RequestEnvelope, ResponseEnvelope, RuntimeUnregisterResponse,
    RuntimeUnregisterTarget, RuntimeUnregistrationReceipt,
    RuntimeUnregistrationReceiptLookupResponse, RuntimeUnregistrationReplayHorizonHealth,
};
use leserpent_runtime::{
    ControlRuntime, DeploymentEffectState, PlanResult, RuntimeError,
    RuntimeUnregisterTarget as RuntimeTarget,
};

use crate::{DebuggerAuthority, orchestra};

pub(crate) const MAX_AUTH_TOKEN_BYTES: usize = 256;

pub trait BootstrapSessionVerifier: Send + Sync {
    fn prove_session(
        &self,
        checkpoint: &DeploymentBootstrapCheckpoint,
    ) -> Result<DaemonSessionProof, String>;
}

pub(crate) fn execute_authenticated(
    runtime: &mut ControlRuntime,
    request: RequestEnvelope,
    bootstrap_verifier: Option<&dyn BootstrapSessionVerifier>,
    writer_fence: Option<&AuthorityWriterFence>,
    channel: crate::capture::Channel,
    debugger: Option<&crate::SharedDebuggerAuthority>,
    capture: Option<&crate::CaptureAuthority>,
) -> ResponseEnvelope {
    if let ProtocolRequest::CaptureRead(read) = request.request {
        use leserpent_protocol::saved_evidence::session::SessionStatus;
        let result = capture
            .ok_or(SessionStatus::Unsupported)
            .and_then(|authority| authority.handle(runtime, read, channel));
        return match result {
            Ok(read) => response(ProtocolResponse::CaptureRead(Box::new(read))),
            Err(reason) => error_response(reason.code(), "capture read did not complete"),
        };
    }
    let local = channel == crate::capture::Channel::Ipc;
    match debugger {
        Some(authority) => match authority.lock() {
            Ok(mut debugger) => execute_request_with_debugger(
                runtime,
                request,
                bootstrap_verifier,
                writer_fence,
                local,
                Some(&mut debugger),
            ),
            Err(_) => error_response(
                "debugger_authority_unavailable",
                "Leselang VM debugger authority is unavailable",
            ),
        },
        None => execute_request(runtime, request, bootstrap_verifier, writer_fence, local),
    }
}

pub(crate) fn execute_request(
    runtime: &mut ControlRuntime,
    request: RequestEnvelope,
    bootstrap_verifier: Option<&dyn BootstrapSessionVerifier>,
    writer_fence: Option<&AuthorityWriterFence>,
    authority_writer_claim_enabled: bool,
) -> ResponseEnvelope {
    execute_request_with_debugger(
        runtime,
        request,
        bootstrap_verifier,
        writer_fence,
        authority_writer_claim_enabled,
        None,
    )
}

pub(crate) fn execute_request_with_debugger(
    runtime: &mut ControlRuntime,
    request: RequestEnvelope,
    bootstrap_verifier: Option<&dyn BootstrapSessionVerifier>,
    writer_fence: Option<&AuthorityWriterFence>,
    authority_writer_claim_enabled: bool,
    debugger: Option<&mut DebuggerAuthority>,
) -> ResponseEnvelope {
    let request = request.request;
    let request = match request {
        ProtocolRequest::DebuggerSessions(request) => {
            return match debugger {
                Some(debugger) => match debugger.sessions(request) {
                    Ok(sessions) => response(ProtocolResponse::DebuggerSessions(sessions)),
                    Err(error) => error_response(error.code(), error.message()),
                },
                None => debugger_unavailable(),
            };
        }
        ProtocolRequest::DebuggerSessionStart(request) => {
            return match debugger {
                Some(debugger) => match debugger.start_session(request) {
                    Ok(session) => response(ProtocolResponse::DebuggerSessionStarted(session)),
                    Err(error) => error_response(error.code(), error.message()),
                },
                None => debugger_unavailable(),
            };
        }
        ProtocolRequest::DebuggerPresentationAcknowledge(request) => {
            return match debugger {
                Some(debugger) => match debugger.acknowledge_presentation(request) {
                    Ok(advanced) => {
                        response(ProtocolResponse::DebuggerPresentationAdvanced(advanced))
                    }
                    Err(error) => error_response(error.code(), error.message()),
                },
                None => debugger_unavailable(),
            };
        }
        ProtocolRequest::Command(command)
            if matches!(&command.command, Command::DebuggerCancel { .. }) =>
        {
            return match debugger {
                Some(debugger) => match debugger.cancel(command) {
                    Ok(cancelled) => response(ProtocolResponse::DebuggerCancelled(cancelled)),
                    Err(error) => error_response(error.code(), error.message()),
                },
                None => debugger_unavailable(),
            };
        }
        request => request,
    };
    if let ProtocolRequest::AuthorityWriterClaim(claim) = &request {
        if !authority_writer_claim_enabled {
            return error_response(
                "authority_writer_claim_unavailable",
                "authority writer claims require the private local transport",
            );
        }
        if claim.principal.id.trim().is_empty()
            || !claim.capabilities.contains(CAPABILITY_AUTHORITY_WRITER)
        {
            return error_response(
                "authority_writer_claim_rejected",
                "authority writer claim requires explicit authority",
            );
        }
        return match runtime.claim_authority_writer(&claim.writer_id) {
            Ok(claim) => response(ProtocolResponse::AuthorityWriterClaimed(
                AuthorityWriterClaimResponse {
                    generation: claim.generation,
                    writer_id: claim.writer_id,
                    replayed: claim.replayed,
                },
            )),
            Err(_) => error_response(
                "authority_writer_claim_failed",
                "authority writer claim failed",
            ),
        };
    }
    if requires_authority_writer_fence(&request) {
        let fenced = runtime.require_authority_writer(
            writer_fence.map(|fence| fence.generation),
            writer_fence.map(|fence| fence.writer_id.as_str()),
        );
        if let Err(error) = fenced {
            return authority_writer_fence_error(error);
        }
    }
    let request = match request {
        ProtocolRequest::Health(_) => {
            return match runtime.heartbeat().and_then(|()| {
                let queue = runtime.effect_queue_stats()?;
                let unregistration_horizon = runtime.runtime_unregistration_replay_horizon()?;
                let orchestra_horizon = runtime.orchestra_delete_replay_horizon()?;
                Ok((queue, unregistration_horizon, orchestra_horizon))
            }) {
                Ok((queue, replay_horizon, orchestra_horizon)) => {
                    response(ProtocolResponse::Health(HealthResponse {
                        status: "ready".into(),
                        authority_owned: true,
                        protocol_schema_version: PROTOCOL_SCHEMA_VERSION,
                        effect_queue: Some(EffectQueueHealth {
                            ready: queue.ready,
                            leased: queue.leased,
                            completed: queue.completed,
                            failed: queue.failed,
                            active: queue.active(),
                            terminal: queue.terminal(),
                            capacity: queue.capacity,
                            saturated: queue.saturated(),
                        }),
                        runtime_unregistration_replay_horizon: Some(
                            RuntimeUnregistrationReplayHorizonHealth {
                                capacity: replay_horizon.capacity,
                                retained: replay_horizon.retained,
                                oldest_generation: replay_horizon.oldest_generation,
                                newest_generation: replay_horizon.newest_generation,
                                next_generation: replay_horizon.next_generation,
                                evicted_through_generation: replay_horizon
                                    .evicted_through_generation,
                            },
                        ),
                        orchestra_delete_replay_horizon: Some(
                            orchestra_delete_replay_horizon_response(orchestra_horizon),
                        ),
                    }))
                }
                Err(_) => error_response("runtime_unavailable", "runtime authority is unavailable"),
            };
        }
        ProtocolRequest::DeploymentReceipt(receipt) => {
            if receipt.principal.id.trim().is_empty()
                || !receipt.capabilities.contains(CAPABILITY_RUNTIME_DEPLOY)
                || IdempotencyKey::new(receipt.request_id.clone()).is_err()
            {
                return error_response("unauthorized", "deployment receipt access was rejected");
            }
            return match runtime
                .deployment_effect_receipt(receipt.command_id.as_str(), &receipt.request_id)
            {
                Ok(Some(result)) => response(ProtocolResponse::DeploymentReceipt(
                    DeploymentReceiptResponse {
                        command_id: receipt.command_id,
                        request_id: receipt.request_id,
                        status: match result.state {
                            DeploymentEffectState::Pending => DeploymentReceiptStatus::Pending,
                            DeploymentEffectState::Completed => DeploymentReceiptStatus::Completed,
                            DeploymentEffectState::Failed => DeploymentReceiptStatus::Failed,
                        },
                        attempt: result.attempt,
                        outcome: result.outcome,
                        error: result.error,
                    },
                )),
                Ok(None) => error_response(
                    "deployment_receipt_not_found",
                    "deployment receipt was not found",
                ),
                Err(RuntimeError::InvalidEffectOutcome(_)) => error_response(
                    "invalid_request",
                    "deployment receipt identity was rejected",
                ),
                Err(_) => error_response("runtime_failed", "deployment receipt lookup failed"),
            };
        }
        ProtocolRequest::OrchestraPersist(request) => {
            if request.principal.id.trim().is_empty()
                || !request.capabilities.contains(CAPABILITY_ORCHESTRA_WRITE)
                || leserpent_protocol::compatibility_v1::validate_orchestra_persistence(
                    &request.envelope,
                )
                .is_err()
            {
                return error_response("invalid_request", "Orchestra persistence was rejected");
            }
            let run = match serde_json::to_vec(&request.envelope.run) {
                Ok(run) => run,
                Err(_) => {
                    return error_response("invalid_request", "Orchestra run could not be encoded");
                }
            };
            let event = match serde_json::to_vec(&request.envelope.event) {
                Ok(event) => event,
                Err(_) => {
                    return error_response(
                        "invalid_request",
                        "Orchestra event could not be encoded",
                    );
                }
            };
            return match runtime.persist_orchestra_run_event(
                &request.envelope.run.run_id,
                &request.envelope.run.runtime_id,
                request.envelope.run.request_id.as_deref(),
                &request.envelope.event.event_type,
                request.envelope.event.from_outcome.as_deref(),
                &request.envelope.event.to_outcome,
                &request.envelope.run.outcome,
                &request.envelope.event.recorded_at,
                &run,
                &event,
            ) {
                Ok(receipt) => {
                    let run = serde_json::from_slice(&receipt.run);
                    let event = serde_json::from_slice(&receipt.event);
                    match (run, event) {
                        (Ok(run), Ok(event)) => response(ProtocolResponse::OrchestraPersisted(
                            OrchestraPersistenceResponse {
                                envelope:
                                    leserpent_protocol::compatibility_v1::LegacyOrchestraPersistenceEnvelope {
                                        run,
                                        event,
                                    },
                                event_count: receipt.event_count,
                            },
                        )),
                        _ => error_response(
                            "runtime_failed",
                            "Orchestra persistence read-back was invalid",
                        ),
                    }
                }
                Err(RuntimeError::Storage(_)) => error_response(
                    "orchestra_persistence_failed",
                    "Orchestra persistence transaction failed",
                ),
                Err(_) => {
                    error_response("runtime_failed", "Orchestra persistence authority failed")
                }
            };
        }
        ProtocolRequest::OrchestraPlanCatalog(request) => {
            return match orchestra::plan_catalog(runtime, &request) {
                Ok(catalog) => response(ProtocolResponse::OrchestraPlanCatalog(catalog)),
                Err(error) => orchestra_authority_error(error),
            };
        }
        ProtocolRequest::OrchestraRunCommand(request) => {
            return match orchestra::run_command(runtime, request) {
                Ok(receipt) => response(ProtocolResponse::OrchestraRunReceipt(receipt)),
                Err(error) => orchestra_authority_error(error),
            };
        }
        ProtocolRequest::OrchestraCancelCommand(request) => {
            return match orchestra::cancel_command(runtime, request) {
                Ok(receipt) => response(ProtocolResponse::OrchestraRunReceipt(receipt)),
                Err(error) => orchestra_authority_error(error),
            };
        }
        ProtocolRequest::OrchestraRetryCommand(request) => {
            return match orchestra::retry_command(runtime, request) {
                Ok(receipt) => response(ProtocolResponse::OrchestraRunReceipt(receipt)),
                Err(error) => orchestra_authority_error(error),
            };
        }
        ProtocolRequest::OrchestraSessionHandoff(request) => {
            return match orchestra::session::handoff(runtime, request) {
                Ok(receipt) => response(ProtocolResponse::OrchestraSessionReceipt(receipt)),
                Err(error) => orchestra_authority_error(error),
            };
        }
        ProtocolRequest::OrchestraHistory(request) => {
            if request.principal.id.trim().is_empty() {
                return error_response("invalid_principal", "principal must not be blank");
            }
            if !request.capabilities.contains(CAPABILITY_ORCHESTRA_WRITE) {
                return error_response("capability_denied", "missing capability 'orchestra.write'");
            }
            if orchestra::reconcile_scope(
                runtime,
                request.runtime_id.as_deref(),
                request.run_id.as_deref(),
            )
            .is_err()
            {
                return error_response(
                    "orchestra_history_failed",
                    "Orchestra history query failed",
                );
            }
            let history = match runtime.load_orchestra_history(
                request.runtime_id.as_deref(),
                request.run_id.as_deref(),
                request.offset,
                request.limit,
            ) {
                Ok(history) => history,
                Err(_) => {
                    return error_response(
                        "orchestra_history_failed",
                        "Orchestra history query failed",
                    );
                }
            };
            let runs = history
                .runs
                .iter()
                .map(|bytes| serde_json::from_slice(bytes))
                .collect::<Result<Vec<_>, _>>();
            let events = history
                .events
                .iter()
                .map(|(event_id, bytes)| {
                    let mut event: leserpent_protocol::compatibility_v1::LegacyOrchestraEvent =
                        serde_json::from_slice(bytes)?;
                    event.event_id = *event_id;
                    Ok::<_, serde_json::Error>(event)
                })
                .collect::<Result<Vec<_>, _>>();
            return match (runs, events) {
                (Ok(runs), Ok(events)) => response(ProtocolResponse::OrchestraHistory(
                    OrchestraHistoryResponse {
                        runs,
                        events,
                        next_offset: history.next_offset,
                    },
                )),
                _ => error_response("runtime_failed", "Orchestra history read-back was invalid"),
            };
        }
        ProtocolRequest::OrchestraDelete(request) => {
            if request.principal.id.trim().is_empty() {
                return error_response("invalid_principal", "principal must not be blank");
            }
            if !request.capabilities.contains(CAPABILITY_ORCHESTRA_WRITE) {
                return error_response("capability_denied", "missing capability 'orchestra.write'");
            }
            return match runtime.delete_orchestra_runtimes(&request.runtime_ids) {
                Ok(deleted) => response(ProtocolResponse::OrchestraDeleted(
                    OrchestraDeleteResponse {
                        deleted_runtime_count: deleted.deleted_runtime_count,
                        deleted_run_count: deleted.deleted_run_count,
                        deleted_event_count: deleted.deleted_event_count,
                    },
                )),
                Err(_) => {
                    error_response("orchestra_delete_failed", "Orchestra history delete failed")
                }
            };
        }
        ProtocolRequest::OrchestraDeleteCommand(request) => {
            if request.principal.id.trim().is_empty() {
                return error_response("invalid_principal", "principal must not be blank");
            }
            if !request.capabilities.contains(CAPABILITY_ORCHESTRA_WRITE) {
                return error_response("capability_denied", "missing capability 'orchestra.write'");
            }
            return match runtime
                .delete_orchestra_runtimes_idempotent(request.command_id, &request.runtime_ids)
            {
                Ok(receipt) => response(ProtocolResponse::OrchestraDeleteReceipt(
                    OrchestraDeleteReceiptResponse {
                        command_id: receipt.command_id,
                        operation_generation: receipt.operation_generation,
                        runtime_ids: receipt.runtime_ids,
                        deleted_runtime_count: receipt.deleted_runtime_count,
                        deleted_run_count: receipt.deleted_run_count,
                        deleted_event_count: receipt.deleted_event_count,
                        committed_at_unix_ms: receipt.committed_at_unix_ms,
                        replayed: receipt.replayed,
                    },
                )),
                Err(error) => orchestra_delete_command_error(error),
            };
        }
        ProtocolRequest::OrchestraDeleteReplayHorizon(request) => {
            if request.principal.id.trim().is_empty() {
                return error_response("invalid_principal", "principal must not be blank");
            }
            if !request.capabilities.contains(CAPABILITY_ORCHESTRA_WRITE) {
                return error_response("capability_denied", "missing capability 'orchestra.write'");
            }
            return match runtime.orchestra_delete_replay_horizon() {
                Ok(horizon) => response(ProtocolResponse::OrchestraDeleteReplayHorizon(
                    orchestra_delete_replay_horizon_response(horizon),
                )),
                Err(_) => error_response(
                    "orchestra_delete_replay_horizon_failed",
                    "Orchestra delete replay horizon is unavailable",
                ),
            };
        }
        ProtocolRequest::OrchestraDeleteReplayCheckpoint(request) => {
            if request.principal.id.trim().is_empty() {
                return error_response("invalid_principal", "principal must not be blank");
            }
            if !request.capabilities.contains(CAPABILITY_ORCHESTRA_WRITE) {
                return error_response("capability_denied", "missing capability 'orchestra.write'");
            }
            return match runtime.checkpoint_orchestra_delete_replay_horizon(
                request.minimum_retained_generation,
                request.observed_through_generation,
            ) {
                Ok(horizon) => response(ProtocolResponse::OrchestraDeleteReplayHorizon(
                    orchestra_delete_replay_horizon_response(horizon),
                )),
                Err(_) => error_response(
                    "orchestra_delete_replay_checkpoint_failed",
                    "Orchestra delete replay checkpoint was rejected",
                ),
            };
        }
        ProtocolRequest::RuntimeUnregister(request) => {
            if request.principal.id.trim().is_empty()
                || !request.capabilities.contains(CAPABILITY_RUNTIME_UNREGISTER)
                || !request.confirmed
            {
                return error_response(
                    "runtime_unregister_rejected",
                    "runtime unregistration requires explicit authority and confirmation",
                );
            }
            let targets = request
                .targets
                .iter()
                .map(|target| RuntimeTarget {
                    runtime_id: target.runtime_id.clone(),
                    expected_revision: target.expected_revision,
                })
                .collect();
            return match runtime.unregister_runtimes(request.command_id.clone(), targets) {
                Ok(result) => response(ProtocolResponse::RuntimeUnregistered(
                    RuntimeUnregisterResponse {
                        command_id: result.command_id,
                        operation_generation: Some(result.operation_generation),
                        removed: request.targets,
                        deleted_orchestra_runtime_count: result.deleted_orchestra_runtime_count,
                        deleted_orchestra_run_count: result.deleted_orchestra_run_count,
                        deleted_orchestra_event_count: result.deleted_orchestra_event_count,
                        removed_at_unix_ms: result.removed_at_unix_ms,
                        replayed: result.replayed,
                    },
                )),
                Err(RuntimeError::Domain(error)) => {
                    leserpent_protocol::domain_error_response(&error)
                }
                Err(_) => {
                    error_response("runtime_unregister_failed", "runtime unregistration failed")
                }
            };
        }
        ProtocolRequest::RuntimeUnregistrationReceipt(request) => {
            if request.principal.id.trim().is_empty()
                || !request.capabilities.contains(CAPABILITY_RUNTIME_READ)
            {
                return error_response(
                    "unauthorized",
                    "runtime unregistration receipt access was rejected",
                );
            }
            return match runtime.runtime_unregistration_receipt(request.command_id.clone()) {
                Ok(lookup) => response(ProtocolResponse::RuntimeUnregistrationReceipt(
                    RuntimeUnregistrationReceiptLookupResponse {
                        command_id: lookup.command_id,
                        receipt: lookup.receipt.map(|receipt| RuntimeUnregistrationReceipt {
                            operation_generation: receipt.operation_generation,
                            removed: receipt
                                .removed
                                .into_iter()
                                .map(|target| RuntimeUnregisterTarget {
                                    runtime_id: target.runtime_id,
                                    expected_revision: target.expected_revision,
                                })
                                .collect(),
                            deleted_orchestra_runtime_count: receipt
                                .deleted_orchestra_runtime_count,
                            deleted_orchestra_run_count: receipt.deleted_orchestra_run_count,
                            deleted_orchestra_event_count: receipt.deleted_orchestra_event_count,
                            removed_at_unix_ms: receipt.removed_at_unix_ms,
                        }),
                        replay_horizon: RuntimeUnregistrationReplayHorizonHealth {
                            capacity: lookup.replay_horizon.capacity,
                            retained: lookup.replay_horizon.retained,
                            oldest_generation: lookup.replay_horizon.oldest_generation,
                            newest_generation: lookup.replay_horizon.newest_generation,
                            next_generation: lookup.replay_horizon.next_generation,
                            evicted_through_generation: lookup
                                .replay_horizon
                                .evicted_through_generation,
                        },
                    },
                )),
                Err(_) => error_response(
                    "runtime_unregistration_receipt_failed",
                    "runtime unregistration receipt lookup failed",
                ),
            };
        }
        ProtocolRequest::BootstrapHandoff(request) => {
            if request.principal.id.trim().is_empty()
                || !request.capabilities.contains(CAPABILITY_HOST_BOOTSTRAP)
            {
                return error_response("unauthorized", "bootstrap handoff access was rejected");
            }
            return match runtime.bootstrap_checkpoint(&request.bootstrap_id) {
                Ok(Some(checkpoint)) => {
                    response(ProtocolResponse::BootstrapHandoff(checkpoint.state))
                }
                Ok(None) => error_response(
                    "bootstrap_handoff_not_found",
                    "bootstrap handoff was not found",
                ),
                Err(_) => error_response("runtime_failed", "bootstrap handoff lookup failed"),
            };
        }
        ProtocolRequest::BootstrapSessionBind(request) => {
            if request.principal.id.trim().is_empty()
                || !request.capabilities.contains(CAPABILITY_HOST_BOOTSTRAP)
                || !request.confirmed
            {
                return error_response("unauthorized", "bootstrap session binding was rejected");
            }
            let checkpoint = match runtime.bootstrap_checkpoint(&request.bootstrap_id) {
                Ok(Some(checkpoint)) => checkpoint,
                Ok(None) => {
                    return error_response(
                        "bootstrap_handoff_not_found",
                        "bootstrap handoff was not found",
                    );
                }
                Err(_) => {
                    return error_response("runtime_failed", "bootstrap handoff lookup failed");
                }
            };
            let Some(verifier) = bootstrap_verifier else {
                return error_response(
                    "bootstrap_verifier_unavailable",
                    "server-side bootstrap session verification is unavailable",
                );
            };
            let proof = match verifier.prove_session(&checkpoint) {
                Ok(proof) => proof,
                Err(_) => {
                    return error_response(
                        "bootstrap_session_unverified",
                        "target daemon session authority could not be verified",
                    );
                }
            };
            return match runtime.bind_bootstrap_session(&request.bootstrap_id, proof) {
                Ok(state) => response(ProtocolResponse::BootstrapHandoff(state)),
                Err(RuntimeError::Bootstrap(_)) => error_response(
                    "bootstrap_session_rejected",
                    "target daemon session identity was rejected",
                ),
                Err(_) => error_response("runtime_failed", "bootstrap session binding failed"),
            };
        }
        request => request,
    };
    let (required_capability, operation) = match request {
        ProtocolRequest::Query(query) => {
            let required_capability = match query.query {
                Query::RuntimeList { .. }
                | Query::RuntimeInspect { .. }
                | Query::RuntimeHistory { .. }
                | Query::RuntimeLogs { .. } => CAPABILITY_RUNTIME_READ,
            };
            (required_capability, PlannedOperation::Query(query))
        }
        ProtocolRequest::Command(command) => {
            let required_capability = match &command.command {
                Command::RuntimeRegister { .. }
                | Command::RuntimeRegistrationUpdate { .. }
                | Command::RuntimeDiscoveryIntake { .. } => {
                    leserpent_domain::CAPABILITY_RUNTIME_REGISTER
                }
                Command::RuntimeRefresh { .. } | Command::RuntimeCapabilitiesRefresh { .. } => {
                    CAPABILITY_RUNTIME_REFRESH
                }
                Command::RuntimeDeploy { .. } => leserpent_domain::CAPABILITY_RUNTIME_DEPLOY,
                Command::DebuggerCancel { .. } => leserpent_domain::CAPABILITY_DEBUGGER_CONTROL,
            };
            (required_capability, PlannedOperation::Command(command))
        }
        _ => {
            return error_response(
                "invalid_request",
                "protocol request was not accepted by its dedicated route",
            );
        }
    };
    match runtime.execute_plan(CommandPlan {
        schema_version: leserpent_domain::COMMAND_PLAN_SCHEMA_VERSION,
        required_capability: required_capability.to_string(),
        operation,
    }) {
        Ok(PlanResult::Query(result)) => response(ProtocolResponse::Query(result)),
        Ok(PlanResult::Command(result)) => response(ProtocolResponse::Command(Box::new(result))),
        Err(RuntimeError::Domain(error)) => leserpent_protocol::domain_error_response(&error),
        Err(RuntimeError::InvalidPlan(_)) => {
            error_response("invalid_request", "protocol command plan is invalid")
        }
        Err(_) => error_response("runtime_failed", "runtime request failed"),
    }
}

fn requires_authority_writer_fence(request: &ProtocolRequest) -> bool {
    match request {
        ProtocolRequest::Command(command) => match &command.command {
            Command::RuntimeRegister { .. }
            | Command::RuntimeRegistrationUpdate { .. }
            | Command::RuntimeDiscoveryIntake { .. }
            | Command::RuntimeRefresh { .. }
            | Command::RuntimeCapabilitiesRefresh { .. }
            | Command::RuntimeDeploy { .. } => true,
            // Debugger commands are rejected by this control runtime and execute
            // only through the separate Leselang VM authority.
            Command::DebuggerCancel { .. } => false,
        },
        ProtocolRequest::OrchestraPersist(_)
        | ProtocolRequest::OrchestraRunCommand(_)
        | ProtocolRequest::OrchestraCancelCommand(_)
        | ProtocolRequest::OrchestraRetryCommand(_)
        | ProtocolRequest::OrchestraSessionHandoff(_)
        | ProtocolRequest::OrchestraDelete(_)
        | ProtocolRequest::OrchestraDeleteCommand(_)
        | ProtocolRequest::OrchestraDeleteReplayCheckpoint(_)
        | ProtocolRequest::RuntimeUnregister(_)
        | ProtocolRequest::BootstrapSessionBind(_) => true,
        ProtocolRequest::Query(_)
        | ProtocolRequest::CaptureRead(_)
        | ProtocolRequest::Health(_)
        | ProtocolRequest::DeploymentReceipt(_)
        | ProtocolRequest::OrchestraPlanCatalog(_)
        | ProtocolRequest::OrchestraHistory(_)
        | ProtocolRequest::OrchestraDeleteReplayHorizon(_)
        | ProtocolRequest::RuntimeUnregistrationReceipt(_)
        | ProtocolRequest::AuthorityWriterClaim(_)
        | ProtocolRequest::BootstrapHandoff(_)
        | ProtocolRequest::DebuggerSessions(_)
        | ProtocolRequest::DebuggerSessionStart(_)
        | ProtocolRequest::DebuggerPresentationAcknowledge(_) => false,
    }
}

fn debugger_unavailable() -> ResponseEnvelope {
    error_response(
        "debugger_authority_unavailable",
        "Leselang VM debugger authority is unavailable",
    )
}

fn authority_writer_fence_error(error: RuntimeError) -> ResponseEnvelope {
    let (code, message) = authority_writer_fence_error_details(&error);
    error_response(code, message)
}

fn orchestra_authority_error(error: orchestra::OrchestraAuthorityError) -> ResponseEnvelope {
    error_response(error.code(), error.message())
}

pub(crate) fn authority_writer_fence_error_details(
    error: &RuntimeError,
) -> (&'static str, &'static str) {
    match error {
        RuntimeError::AuthorityWriterFence(
            leserpent_runtime::AuthorityWriterFenceError::Required,
        ) => (
            "authority_writer_fence_required",
            "authority mutation requires the active writer fence",
        ),
        RuntimeError::AuthorityWriterFence(
            leserpent_runtime::AuthorityWriterFenceError::Rejected,
        ) => (
            "authority_writer_fence_rejected",
            "authority mutation was submitted by a stale writer",
        ),
        _ => (
            "authority_writer_fence_failed",
            "authority writer fence validation failed",
        ),
    }
}

fn orchestra_delete_command_error(error: RuntimeError) -> ResponseEnvelope {
    match error {
        RuntimeError::Domain(error) => leserpent_protocol::domain_error_response(&error),
        RuntimeError::OrchestraDeleteReplayHorizonSaturated => error_response(
            "orchestra_delete_replay_horizon_saturated",
            "cleanup receipt admission is blocked; persist reconciliation audit and advance its checkpoint",
        ),
        _ => error_response(
            "orchestra_delete_command_failed",
            "idempotent Orchestra history delete failed",
        ),
    }
}

fn orchestra_delete_replay_horizon_response(
    horizon: leserpent_runtime::OrchestraDeleteReplayHorizon,
) -> OrchestraDeleteReplayHorizonResponse {
    let admission_blocked = horizon.admission_blocked();
    let admission_pressure = match horizon.admission_pressure() {
        leserpent_runtime::OrchestraDeleteReplayAdmissionPressure::Healthy => {
            OrchestraDeleteReplayAdmissionPressure::Healthy
        }
        leserpent_runtime::OrchestraDeleteReplayAdmissionPressure::Warning => {
            OrchestraDeleteReplayAdmissionPressure::Warning
        }
        leserpent_runtime::OrchestraDeleteReplayAdmissionPressure::Critical => {
            OrchestraDeleteReplayAdmissionPressure::Critical
        }
        leserpent_runtime::OrchestraDeleteReplayAdmissionPressure::Blocked => {
            OrchestraDeleteReplayAdmissionPressure::Blocked
        }
    };
    OrchestraDeleteReplayHorizonResponse {
        capacity: horizon.capacity,
        retained: horizon.retained,
        available_capacity: horizon.available_capacity(),
        warning_available_capacity:
            leserpent_runtime::ORCHESTRA_DELETE_REPLAY_WARNING_AVAILABLE_CAPACITY,
        critical_available_capacity:
            leserpent_runtime::ORCHESTRA_DELETE_REPLAY_CRITICAL_AVAILABLE_CAPACITY,
        warning_recovery_available_capacity:
            leserpent_runtime::ORCHESTRA_DELETE_REPLAY_WARNING_RECOVERY_AVAILABLE_CAPACITY,
        critical_recovery_available_capacity:
            leserpent_runtime::ORCHESTRA_DELETE_REPLAY_CRITICAL_RECOVERY_AVAILABLE_CAPACITY,
        checkpoint_lag_generations: horizon.checkpoint_lag_generations(),
        saturated: horizon.saturated(),
        admission_state: if admission_blocked {
            OrchestraDeleteReplayAdmissionState::BlockedByReconciliationAudit
        } else {
            OrchestraDeleteReplayAdmissionState::Ready
        },
        admission_pressure,
        operator_action: horizon
            .operator_action_required()
            .then_some(OrchestraDeleteReplayOperatorAction::PersistAuditAndAdvanceCheckpoint),
        oldest_generation: horizon.oldest_generation,
        newest_generation: horizon.newest_generation,
        next_generation: horizon.next_generation,
        evicted_through_generation: horizon.evicted_through_generation,
        protected_from_generation: horizon.protected_from_generation,
        checkpointed_through_generation: horizon.checkpointed_through_generation,
    }
}

pub(crate) fn error_response(code: &str, message: &str) -> ResponseEnvelope {
    response(ProtocolResponse::Error(ProtocolError {
        code: code.to_string(),
        message: message.to_string(),
    }))
}

pub(crate) fn validate_auth_token(token: &str) -> Result<(), String> {
    if token.len() < 32
        || token.len() > MAX_AUTH_TOKEN_BYTES
        || !token.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err("authentication token must contain 32 to 256 visible ASCII bytes".into());
    }
    Ok(())
}

pub(crate) fn constant_time_equals(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    let length = left.len().max(right.len());
    for index in 0..length {
        difference |= usize::from(
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0),
        );
    }
    difference == 0
}

fn response(response: ProtocolResponse) -> ResponseEnvelope {
    ResponseEnvelope {
        schema_version: PROTOCOL_SCHEMA_VERSION,
        response,
    }
}

#[cfg(test)]
mod tests {
    mod session;

    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use leselang_command::PresentationOperation;
    use leselang_ui::DebuggerState;
    use leserpent_domain::bootstrap::{
        BOOTSTRAP_SESSION_PROTOCOL_VERSION, BootstrapId, BootstrapPhase, BootstrapTarget,
        BootstrapTransport, CredentialHandle, DaemonId, DeploymentBootstrapSnapshot,
    };
    use leserpent_domain::{
        CAPABILITY_DEBUGGER_CONTROL, CapabilitySet, Command, CommandEnvelope, CommandId,
        CommandOrigin, Confirmation, DOMAIN_SCHEMA_VERSION, IdempotencyKey, Principal, Revision,
        RuntimeId,
    };
    use leserpent_hir::CAPABILITY_UI_PRESENTATION;
    use leserpent_protocol::{
        AuthorityWriterClaimRequest, BootstrapHandoffRequest, BootstrapSessionBindRequest,
        CAPABILITY_AUTHORITY_WRITER, DebuggerMutationStatus,
        DebuggerPresentationAcknowledgeRequest, DebuggerPresentationOutcome,
        DebuggerPresentationStatus, DebuggerSessionStartRequest, DebuggerSessionsRequest,
        OrchestraCancelCommandRequest, OrchestraPlanCatalogRequest, OrchestraRunCommandRequest,
        ProtocolRequest,
    };

    use super::*;

    struct FixedVerifier {
        proof: DaemonSessionProof,
    }

    impl BootstrapSessionVerifier for FixedVerifier {
        fn prove_session(
            &self,
            _checkpoint: &DeploymentBootstrapCheckpoint,
        ) -> Result<DaemonSessionProof, String> {
            Ok(self.proof.clone())
        }
    }

    fn temp_database() -> PathBuf {
        temp_database_at(SystemTime::now())
    }

    fn temp_database_at(now: SystemTime) -> PathBuf {
        // The wall clock can return one tick to multiple test threads.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let tick = now.duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "leserpent-wire-bootstrap-{}-{tick}-{index}.sqlite",
            std::process::id()
        ))
    }

    #[test]
    fn wire_databases_remain_distinct_in_one_clock_tick() {
        let tick = SystemTime::now();
        assert_ne!(temp_database_at(tick), temp_database_at(tick));
    }

    #[test]
    fn authority_writer_claim_is_unavailable_outside_private_ipc() {
        let path = temp_database();
        let mut runtime = ControlRuntime::open(&path).unwrap();
        let claim = RequestEnvelope {
            schema_version: PROTOCOL_SCHEMA_VERSION,
            request: ProtocolRequest::AuthorityWriterClaim(AuthorityWriterClaimRequest {
                principal: Principal {
                    id: "operator".into(),
                },
                capabilities: CapabilitySet::new([CAPABILITY_AUTHORITY_WRITER]),
                writer_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            }),
        };

        let rejected = execute_request(&mut runtime, claim, None, None, false);
        assert!(matches!(
            rejected.response,
            ProtocolResponse::Error(ref error)
                if error.code == "authority_writer_claim_unavailable"
        ));
        runtime.require_authority_writer(None, None).unwrap();

        drop(runtime);
        fs::remove_file(path).unwrap();
    }

    fn seed_bootstrapped(runtime: &mut ControlRuntime) -> BootstrapId {
        let bootstrap_id = BootstrapId::new("bootstrap-wire-1").unwrap();
        runtime
            .enqueue_effect(
                "bootstrap-wire-effect",
                "leserpent.host.bootstrap",
                b"request",
                3,
            )
            .unwrap();
        let lease = runtime
            .claim_effect("wire-worker", Duration::from_secs(30))
            .unwrap()
            .unwrap();
        let checkpoint = DeploymentBootstrapCheckpoint::new(
            1,
            DeploymentBootstrapSnapshot {
                bootstrap_id: bootstrap_id.clone(),
                phase: BootstrapPhase::Bootstrapped,
                target: BootstrapTarget {
                    transport: BootstrapTransport::Ssh,
                    host: "host.example".into(),
                    port: 22,
                },
                bootstrap_credential_present: true,
                daemon_id: Some(DaemonId::new("daemon-host-example").unwrap()),
                endpoint: Some("https://host.example:9443/".into()),
                generation: Some("a".repeat(64)),
                install_profile: Some("system".into()),
                session_credential_handle: Some(
                    CredentialHandle::new("vault:leserpentd:host-example").unwrap(),
                ),
                trust_credential_handle: Some(
                    CredentialHandle::new("vault:leserpent-ca:host-example").unwrap(),
                ),
                fault_code: None,
                mutation_authorized: false,
            },
            Some(CredentialHandle::new("vault:ssh:host-example").unwrap()),
        )
        .unwrap();
        runtime
            .complete_bootstrap_effect(&lease, b"outcome", &checkpoint)
            .unwrap();
        bootstrap_id
    }

    fn query(bootstrap_id: &BootstrapId) -> RequestEnvelope {
        RequestEnvelope {
            schema_version: PROTOCOL_SCHEMA_VERSION,
            request: ProtocolRequest::BootstrapHandoff(BootstrapHandoffRequest {
                principal: Principal {
                    id: "operator-a".into(),
                },
                capabilities: CapabilitySet::new([CAPABILITY_HOST_BOOTSTRAP]),
                bootstrap_id: bootstrap_id.clone(),
            }),
        }
    }

    fn bind(bootstrap_id: &BootstrapId) -> RequestEnvelope {
        RequestEnvelope {
            schema_version: PROTOCOL_SCHEMA_VERSION,
            request: ProtocolRequest::BootstrapSessionBind(BootstrapSessionBindRequest {
                principal: Principal {
                    id: "operator-a".into(),
                },
                capabilities: CapabilitySet::new([CAPABILITY_HOST_BOOTSTRAP]),
                bootstrap_id: bootstrap_id.clone(),
                confirmed: true,
            }),
        }
    }

    fn command(command: Command) -> ProtocolRequest {
        ProtocolRequest::Command(CommandEnvelope {
            schema_version: DOMAIN_SCHEMA_VERSION,
            command_id: CommandId::new("writer-policy-command").unwrap(),
            idempotency_key: IdempotencyKey::new("writer-policy-request").unwrap(),
            expected_revision: None,
            principal: Principal {
                id: "operator-a".into(),
            },
            capabilities: CapabilitySet::default(),
            origin: CommandOrigin::CompatibilityAdapter,
            confirmation: Confirmation::NotRequired,
            dry_run: false,
            command,
        })
    }

    fn debugger_command(session_id: &str, dry_run: bool) -> RequestEnvelope {
        RequestEnvelope {
            schema_version: PROTOCOL_SCHEMA_VERSION,
            request: ProtocolRequest::Command(CommandEnvelope {
                schema_version: DOMAIN_SCHEMA_VERSION,
                command_id: CommandId::new("debugger-wire-command").unwrap(),
                idempotency_key: IdempotencyKey::new("debugger-wire-idempotency").unwrap(),
                expected_revision: Some(Revision(7)),
                principal: Principal {
                    id: "debugger-operator".into(),
                },
                capabilities: CapabilitySet::new([CAPABILITY_DEBUGGER_CONTROL]),
                origin: CommandOrigin::Gui,
                confirmation: if dry_run {
                    Confirmation::NotRequired
                } else {
                    Confirmation::Confirmed
                },
                dry_run,
                command: Command::DebuggerCancel {
                    session_id: session_id.into(),
                },
            }),
        }
    }

    fn proof(bootstrap_id: &BootstrapId, daemon_id: &str) -> DaemonSessionProof {
        DaemonSessionProof {
            bootstrap_id: bootstrap_id.clone(),
            daemon_id: DaemonId::new(daemon_id).unwrap(),
            session_credential_handle: CredentialHandle::new("vault:leserpentd:host-example")
                .unwrap(),
            trust_credential_handle: CredentialHandle::new("vault:leserpent-ca:host-example")
                .unwrap(),
            authority_owned: true,
            protocol_schema_version: BOOTSTRAP_SESSION_PROTOCOL_VERSION,
        }
    }

    #[test]
    fn cleanup_horizon_saturation_is_an_actionable_wire_error() {
        let response =
            orchestra_delete_command_error(RuntimeError::OrchestraDeleteReplayHorizonSaturated);
        assert!(matches!(
            response.response,
            ProtocolResponse::Error(ref error)
                if error.code == "orchestra_delete_replay_horizon_saturated"
                    && error.message.contains("advance its checkpoint")
        ));
    }

    #[test]
    fn writer_fence_policy_covers_refresh_and_session_binding_mutations() {
        let runtime_id = RuntimeId::new("runtime-writer-policy").unwrap();
        assert!(requires_authority_writer_fence(&command(
            Command::RuntimeRefresh {
                runtime_id: runtime_id.clone(),
            }
        )));
        assert!(requires_authority_writer_fence(&command(
            Command::RuntimeCapabilitiesRefresh { runtime_id }
        )));

        let bootstrap_id = BootstrapId::new("bootstrap-writer-policy").unwrap();
        assert!(requires_authority_writer_fence(
            &bind(&bootstrap_id).request
        ));
        assert!(!requires_authority_writer_fence(
            &query(&bootstrap_id).request
        ));
        assert!(!requires_authority_writer_fence(&command(
            Command::DebuggerCancel {
                session_id: "debugger-session-1".into(),
            }
        )));
        let principal = Principal {
            id: "operator-a".into(),
        };
        let orchestra_capabilities = CapabilitySet::new([CAPABILITY_ORCHESTRA_WRITE]);
        assert!(!requires_authority_writer_fence(
            &ProtocolRequest::OrchestraPlanCatalog(OrchestraPlanCatalogRequest {
                principal: principal.clone(),
                capabilities: orchestra_capabilities.clone(),
                runtime_id: RuntimeId::new("runtime-a").unwrap(),
            })
        ));
        assert!(requires_authority_writer_fence(
            &ProtocolRequest::OrchestraRunCommand(OrchestraRunCommandRequest {
                principal: principal.clone(),
                capabilities: orchestra_capabilities.clone(),
                command_id: CommandId::new("orchestra-run-0001").unwrap(),
                runtime_id: RuntimeId::new("runtime-a").unwrap(),
                plan_id: "runtime_triage".into(),
                expected_plan_revision: "orchestra-v1-1-runtime_triage".into(),
                confirmed: true,
                approved_by: None,
                approval_note: None,
            })
        ));
        assert!(requires_authority_writer_fence(
            &ProtocolRequest::OrchestraCancelCommand(OrchestraCancelCommandRequest {
                principal,
                capabilities: orchestra_capabilities,
                command_id: CommandId::new("orchestra-cancel-0001").unwrap(),
                runtime_id: RuntimeId::new("runtime-a").unwrap(),
                run_id: "orun-orchestra-run-0001".into(),
                confirmed: true,
            })
        ));
    }

    #[test]
    fn wire_orchestra_plan_and_run_use_rust_authority_and_writer_fence() {
        let path = temp_database();
        let mut runtime = ControlRuntime::open(&path).unwrap();
        let runtime_id = RuntimeId::new("runtime-a").unwrap();
        runtime
            .register_runtime(runtime_id.clone(), "Runtime A", "https://runtime-a.invalid")
            .unwrap();
        let principal = Principal {
            id: "operator-a".into(),
        };
        let capabilities = CapabilitySet::new([CAPABILITY_ORCHESTRA_WRITE]);
        let plan = execute_request(
            &mut runtime,
            RequestEnvelope {
                schema_version: PROTOCOL_SCHEMA_VERSION,
                request: ProtocolRequest::OrchestraPlanCatalog(OrchestraPlanCatalogRequest {
                    principal: principal.clone(),
                    capabilities: capabilities.clone(),
                    runtime_id: runtime_id.clone(),
                }),
            },
            None,
            None,
            false,
        );
        let ProtocolResponse::OrchestraPlanCatalog(catalog) = plan.response else {
            panic!("Rust Orchestra plan catalog was not returned");
        };
        let revision = catalog
            .plans
            .iter()
            .find(|plan| plan.plan_id == "runtime_triage")
            .unwrap()
            .revision
            .clone();

        let writer_id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let writer = runtime.claim_authority_writer(writer_id).unwrap();
        let request = RequestEnvelope {
            schema_version: PROTOCOL_SCHEMA_VERSION,
            request: ProtocolRequest::OrchestraRunCommand(OrchestraRunCommandRequest {
                principal,
                capabilities,
                command_id: CommandId::new("orchestra-run-wire-0001").unwrap(),
                runtime_id,
                plan_id: "runtime_triage".into(),
                expected_plan_revision: revision,
                confirmed: true,
                approved_by: None,
                approval_note: None,
            }),
        };
        let unfenced = execute_request(&mut runtime, request.clone(), None, None, false);
        assert!(matches!(
            unfenced.response,
            ProtocolResponse::Error(ref error)
                if error.code == "authority_writer_fence_required"
        ));
        let fenced = execute_request(
            &mut runtime,
            request,
            None,
            Some(&AuthorityWriterFence {
                generation: writer.generation,
                writer_id: writer.writer_id,
            }),
            false,
        );
        assert!(matches!(
            fenced.response,
            ProtocolResponse::OrchestraRunReceipt(ref receipt)
                if receipt.operation == leserpent_protocol::OrchestraControlOperation::Run
                    && receipt.run.outcome == "queued"
                    && !receipt.replayed
        ));
        drop(runtime);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn cleanup_horizon_warning_is_actionable_before_admission_blocks() {
        let response = orchestra_delete_replay_horizon_response(
            leserpent_runtime::OrchestraDeleteReplayHorizon {
                capacity: 4_096,
                retained: 3_584,
                oldest_generation: Some(1),
                newest_generation: Some(3_584),
                next_generation: 3_585,
                evicted_through_generation: 0,
                protected_from_generation: Some(1),
                checkpointed_through_generation: None,
            },
        );
        assert_eq!(response.available_capacity, 512);
        assert!(!response.saturated);
        assert_eq!(
            response.admission_state,
            OrchestraDeleteReplayAdmissionState::Ready
        );
        assert_eq!(
            response.admission_pressure,
            OrchestraDeleteReplayAdmissionPressure::Warning
        );
        assert_eq!(
            response.operator_action,
            Some(OrchestraDeleteReplayOperatorAction::PersistAuditAndAdvanceCheckpoint)
        );
    }

    #[test]
    fn wire_handoff_requires_server_side_proof_before_session_binding() {
        let path = temp_database();
        let mut runtime = ControlRuntime::open(&path).unwrap();
        let bootstrap_id = seed_bootstrapped(&mut runtime);

        let queried = execute_request(&mut runtime, query(&bootstrap_id), None, None, false);
        assert!(matches!(
            queried.response,
            ProtocolResponse::BootstrapHandoff(ref state)
                if state.phase == BootstrapPhase::Bootstrapped
                    && !state.mutation_authorized
        ));
        let unavailable = execute_request(&mut runtime, bind(&bootstrap_id), None, None, false);
        assert!(matches!(
            unavailable.response,
            ProtocolResponse::Error(ref error)
                if error.code == "bootstrap_verifier_unavailable"
        ));

        let wrong = FixedVerifier {
            proof: proof(&bootstrap_id, "daemon-wrong"),
        };
        let rejected =
            execute_request(&mut runtime, bind(&bootstrap_id), Some(&wrong), None, false);
        assert!(matches!(
            rejected.response,
            ProtocolResponse::Error(ref error)
                if error.code == "bootstrap_session_rejected"
        ));
        assert_eq!(
            runtime
                .bootstrap_checkpoint(&bootstrap_id)
                .unwrap()
                .unwrap()
                .revision,
            1
        );

        let verifier = FixedVerifier {
            proof: proof(&bootstrap_id, "daemon-host-example"),
        };
        let bound = execute_request(
            &mut runtime,
            bind(&bootstrap_id),
            Some(&verifier),
            None,
            false,
        );
        assert!(matches!(
            &bound.response,
            ProtocolResponse::BootstrapHandoff(state)
                if state.phase == BootstrapPhase::SessionBound && state.mutation_authorized
        ));
        let replay = execute_request(
            &mut runtime,
            bind(&bootstrap_id),
            Some(&verifier),
            None,
            false,
        );
        assert_eq!(replay, bound);
        assert_eq!(
            runtime
                .bootstrap_checkpoint(&bootstrap_id)
                .unwrap()
                .unwrap()
                .revision,
            2
        );
        drop(runtime);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn wire_debugger_lifecycle_uses_persistent_rust_vm_authority() {
        let path = temp_database();
        let mut runtime = ControlRuntime::open(&path).unwrap();
        let mut debugger = DebuggerAuthority::for_database(&path).unwrap();
        let session_id = "debugger-wire-session";
        let start = RequestEnvelope {
            schema_version: PROTOCOL_SCHEMA_VERSION,
            request: ProtocolRequest::DebuggerSessionStart(DebuggerSessionStartRequest {
                principal: Principal {
                    id: "debugger-operator".into(),
                },
                capabilities: CapabilitySet::new([CAPABILITY_DEBUGGER_CONTROL]),
                session_id: session_id.into(),
                source: "fn main() = runtime.inspect(runtime_id: \"runtime-a\")".into(),
                expected_revision: Some(Revision(7)),
                timeout_ms: 300_000,
            }),
        };

        let unavailable = execute_request(&mut runtime, start.clone(), None, None, false);
        assert!(matches!(
            unavailable.response,
            ProtocolResponse::Error(ref error)
                if error.code == "debugger_authority_unavailable"
        ));
        let started = execute_request_with_debugger(
            &mut runtime,
            start,
            None,
            None,
            false,
            Some(&mut debugger),
        );
        let ProtocolResponse::DebuggerSessionStarted(started) = started.response else {
            panic!("Rust debugger session was not returned");
        };
        assert_eq!(
            started.session.projection.state,
            DebuggerState::WaitingEffect
        );
        assert_eq!(started.session.document.revision, Revision(7));

        let listed = execute_request_with_debugger(
            &mut runtime,
            RequestEnvelope {
                schema_version: PROTOCOL_SCHEMA_VERSION,
                request: ProtocolRequest::DebuggerSessions(DebuggerSessionsRequest {
                    principal: Principal {
                        id: "debugger-operator".into(),
                    },
                    capabilities: CapabilitySet::new([CAPABILITY_DEBUGGER_CONTROL]),
                    session_id: Some(session_id.into()),
                }),
            },
            None,
            None,
            false,
            Some(&mut debugger),
        );
        assert!(matches!(
            listed.response,
            ProtocolResponse::DebuggerSessions(ref sessions)
                if sessions.sessions == vec![started.session.clone()]
        ));

        let planned = execute_request_with_debugger(
            &mut runtime,
            debugger_command(session_id, true),
            None,
            None,
            false,
            Some(&mut debugger),
        );
        assert!(matches!(
            planned.response,
            ProtocolResponse::DebuggerCancelled(ref response)
                if response.status == DebuggerMutationStatus::Planned
                    && response.session.projection.state == DebuggerState::WaitingEffect
                    && response.audited_at_ms.is_none()
        ));

        let command = debugger_command(session_id, false);
        let applied = execute_request_with_debugger(
            &mut runtime,
            command.clone(),
            None,
            None,
            false,
            Some(&mut debugger),
        );
        assert!(matches!(
            applied.response,
            ProtocolResponse::DebuggerCancelled(ref response)
                if response.status == DebuggerMutationStatus::Applied
                    && response.session.projection.state == DebuggerState::Cancelled
                    && response.session.projection.revision == Revision(8)
                    && response.audited_at_ms.is_some()
        ));
        assert_eq!(
            execute_request_with_debugger(
                &mut runtime,
                command,
                None,
                None,
                false,
                Some(&mut debugger),
            ),
            applied
        );

        drop(debugger);
        drop(runtime);
        fs::remove_dir_all(path.with_file_name(format!(
            "{}.leselang-debugger",
            path.file_name().unwrap().to_string_lossy()
        )))
        .unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn wire_live_presentation_reenters_the_rust_vm_without_exposing_continuations() {
        let path = temp_database();
        let mut runtime = ControlRuntime::open(&path).unwrap();
        let mut debugger = DebuggerAuthority::for_database(&path).unwrap();
        let session_id = "debugger-wire-presentation";
        let started = execute_request_with_debugger(
            &mut runtime,
            RequestEnvelope {
                schema_version: PROTOCOL_SCHEMA_VERSION,
                request: ProtocolRequest::DebuggerSessionStart(DebuggerSessionStartRequest {
                    principal: Principal {
                        id: "debugger-operator".into(),
                    },
                    capabilities: CapabilitySet::new([CAPABILITY_DEBUGGER_CONTROL]),
                    session_id: session_id.into(),
                    source: "fn main() = ui.assert_visible(node_id: \"remote-fleet\")".into(),
                    expected_revision: Some(Revision(7)),
                    timeout_ms: 300_000,
                }),
            },
            None,
            None,
            false,
            Some(&mut debugger),
        );
        let ProtocolResponse::DebuggerSessionStarted(started) = started.response else {
            panic!("Rust debugger presentation session was not returned");
        };
        assert_eq!(
            started.session.pending_presentation,
            Some(PresentationOperation::AssertVisible {
                node_id: "remote-fleet".into(),
            })
        );
        let pending = started
            .session
            .projection
            .pending_effect
            .as_ref()
            .expect("presentation remains suspended");
        let acknowledgement = RequestEnvelope {
            schema_version: PROTOCOL_SCHEMA_VERSION,
            request: ProtocolRequest::DebuggerPresentationAcknowledge(
                DebuggerPresentationAcknowledgeRequest {
                    principal: Principal {
                        id: "debugger-operator".into(),
                    },
                    capabilities: CapabilitySet::new([
                        CAPABILITY_DEBUGGER_CONTROL,
                        CAPABILITY_UI_PRESENTATION,
                    ]),
                    session_id: session_id.into(),
                    effect_id: pending.effect_id.clone(),
                    expected_revision: started.session.projection.revision,
                    outcome: DebuggerPresentationOutcome::Applied {
                        node_id: "remote-fleet".into(),
                        focused_node_id: None,
                    },
                },
            ),
        };
        let advanced = execute_request_with_debugger(
            &mut runtime,
            acknowledgement.clone(),
            None,
            None,
            false,
            Some(&mut debugger),
        );
        assert!(matches!(
            advanced.response,
            ProtocolResponse::DebuggerPresentationAdvanced(ref response)
                if response.status == DebuggerPresentationStatus::Applied
                    && response.effect_id == pending.effect_id
                    && response.acknowledged_at_ms > 0
                    && response.session.projection.state == DebuggerState::Completed
                    && response.session.projection.revision == Revision(8)
                    && response.session.projection.pending_effect.is_none()
                    && response.session.pending_presentation.is_none()
        ));
        assert_eq!(
            execute_request_with_debugger(
                &mut runtime,
                acknowledgement,
                None,
                None,
                false,
                Some(&mut debugger),
            ),
            advanced
        );

        drop(debugger);
        drop(runtime);
        fs::remove_dir_all(path.with_file_name(format!(
            "{}.leselang-debugger",
            path.file_name().unwrap().to_string_lossy()
        )))
        .unwrap();
        fs::remove_file(path).unwrap();
    }
}
