//! Bounded, non-durable reads on the existing authenticated wire. The daemon
//! loop must never wait for a target while holding the runtime's owner lease.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use leserpent_adapters::{CaptureReader, GewyvernTargetCatalog, SecretStore};
use leserpent_domain::{
    CAPABILITY_RUNTIME_READ, COMMAND_PLAN_SCHEMA_VERSION, CommandPlan, DOMAIN_SCHEMA_VERSION,
    DomainError, PlannedOperation, Principal, Query, QueryEnvelope, QueryResult, RuntimeProjection,
    bootstrap::DaemonId,
};
use leserpent_protocol::saved_evidence::session::{
    CaptureCursor, CaptureReadRequest, CaptureReadResponse, Publication, SessionStatus,
};
use leserpent_runtime::{ControlRuntime, PlanResult, RuntimeError};
use ring::rand::{SecureRandom, SystemRandom};

const MAX_READS: usize = 8;
const LIFETIME: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Channel {
    Ipc,
    Remote,
}

struct Pending {
    reader: CaptureReader,
    principal: Principal,
    channel: Channel,
    deadline: Instant,
    worker: JoinHandle<Result<Publication, SessionStatus>>,
}

#[derive(Clone)]
pub struct CaptureAuthority {
    id: DaemonId,
    catalog: GewyvernTargetCatalog,
    secrets: Arc<dyn SecretStore>,
    reads: Arc<Mutex<BTreeMap<String, Pending>>>,
}

fn nonce() -> Result<String, SessionStatus> {
    let mut bytes = [0; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| SessionStatus::Unavailable)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

// Run the same read-only domain query as runtime inspect. This checks the
// journal owner, principal and capability without a second authorization policy.
fn authorized_projection(
    runtime: &mut ControlRuntime,
    request: &CaptureReadRequest,
) -> Result<RuntimeProjection, SessionStatus> {
    let query = QueryEnvelope {
        schema_version: DOMAIN_SCHEMA_VERSION,
        principal: request.principal.clone(),
        capabilities: request.capabilities.clone(),
        query: Query::RuntimeInspect {
            runtime_id: request.runtime_id.clone(),
        },
    };
    match runtime.execute_plan(CommandPlan {
        schema_version: COMMAND_PLAN_SCHEMA_VERSION,
        required_capability: CAPABILITY_RUNTIME_READ.into(),
        operation: PlannedOperation::Query(query),
    }) {
        Ok(PlanResult::Query(QueryResult::RuntimeInspect { runtime, .. })) => Ok(runtime),
        Err(
            RuntimeError::InvalidPlan(_) | RuntimeError::Domain(DomainError::Unauthorized { .. }),
        ) => Err(SessionStatus::Denied),
        Err(RuntimeError::Domain(DomainError::RuntimeNotFound { .. })) => {
            Err(SessionStatus::NotRegistered)
        }
        _ => Err(SessionStatus::Unavailable),
    }
}

fn reap(reads: &mut BTreeMap<String, Pending>, now: Instant) {
    // Running workers count against the bound even after the client goes away.
    reads.retain(|_, read| now < read.deadline || !read.worker.is_finished());
}

impl CaptureAuthority {
    pub fn new(
        catalog: GewyvernTargetCatalog,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, String> {
        // Intentionally neither a persistent host id nor a database owner token.
        let id = nonce().map_err(|_| "cannot create daemon read identity")?;
        Ok(Self {
            id: DaemonId::new(format!("daemon-{id}"))
                .map_err(|_| "invalid daemon read identity")?,
            catalog,
            secrets,
            reads: Arc::default(),
        })
    }

    pub fn reap_expired(&self) {
        if let Ok(mut reads) = self.reads.try_lock() {
            reap(&mut reads, Instant::now());
        }
    }

    pub(crate) fn handle(
        &self,
        runtime: &mut ControlRuntime,
        request: CaptureReadRequest,
        channel: Channel,
    ) -> Result<CaptureReadResponse, SessionStatus> {
        let projection = authorized_projection(runtime, &request)?;
        if request
            .expected_revision
            .is_some_and(|expected| expected != projection.revision)
        {
            return Err(SessionStatus::RevisionMismatch);
        }
        let mut reads = self.reads.lock().map_err(|_| SessionStatus::Unavailable)?;
        let now = Instant::now();
        reap(&mut reads, now);
        if let Some(cursor) = request.cursor {
            if cursor.authority != self.id
                || request.expected_revision != Some(cursor.revision)
                || !cursor.matches(&projection.id, Some(projection.revision))
            {
                return Err(SessionStatus::SessionChanged);
            }
            let pending = reads
                .get(&cursor.read_id)
                .ok_or(SessionStatus::SessionChanged)?;
            if pending.channel != channel
                || pending.principal != request.principal
                || pending.reader.cursor() != &cursor
            {
                return Err(SessionStatus::SessionChanged);
            }
            if now >= pending.deadline {
                return Err(SessionStatus::TimedOut);
            }
            pending.reader.check_registration()?;
            if !pending.worker.is_finished() {
                return Ok(CaptureReadResponse {
                    cursor,
                    publication: None,
                });
            }
            let pending = reads
                .remove(&cursor.read_id)
                .ok_or(SessionStatus::SessionChanged)?;
            drop(reads);
            let publication = pending
                .worker
                .join()
                .map_err(|_| SessionStatus::Unavailable)??;
            pending.reader.check_registration()?;
            return Ok(CaptureReadResponse {
                cursor,
                publication: Some(publication),
            });
        }

        if reads.len() >= MAX_READS {
            return Err(SessionStatus::Busy);
        }
        let cursor = CaptureCursor {
            authority: self.id.clone(),
            runtime_id: projection.id.clone(),
            revision: projection.revision,
            read_id: nonce()?,
        };
        if reads.contains_key(&cursor.read_id) {
            return Err(SessionStatus::Busy);
        }
        let reader = CaptureReader::resolve(&self.catalog, &projection, cursor.clone())?;
        let task = reader.clone();
        let secrets = self.secrets.clone();
        let worker = Builder::new()
            .name("capture-read".into())
            .spawn(move || task.read(secrets.as_ref()))
            .map_err(|_| SessionStatus::Busy)?;
        reads.insert(
            cursor.read_id.clone(),
            Pending {
                reader,
                principal: request.principal,
                channel,
                deadline: now + LIFETIME,
                worker,
            },
        );
        Ok(CaptureReadResponse {
            cursor,
            publication: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use leserpent_adapters::{EmptySecretStore, GewyvernTarget, SecretKey};
    use leserpent_domain::{CapabilitySet, Revision, RuntimeId};

    const ENDPOINT: &str = "http://127.0.0.1:9055";

    fn fixture() -> (CaptureAuthority, ControlRuntime, CaptureReadRequest) {
        let mut runtime = ControlRuntime::default();
        let id = RuntimeId::new("dns").unwrap();
        runtime
            .register_runtime(id.clone(), "test", ENDPOINT)
            .unwrap();
        // Missing credential terminates the worker before any connection.
        let target = GewyvernTarget::loopback(
            "127.0.0.1:9055".parse().unwrap(),
            Some(SecretKey::new("fixture").unwrap()),
        )
        .unwrap();
        let catalog = GewyvernTargetCatalog::new([("dns".into(), target)]).unwrap();
        let authority = CaptureAuthority::new(catalog, Arc::new(EmptySecretStore)).unwrap();
        (
            authority,
            runtime,
            CaptureReadRequest {
                principal: Principal {
                    id: "reader".into(),
                },
                capabilities: CapabilitySet::new([CAPABILITY_RUNTIME_READ]),
                runtime_id: id,
                expected_revision: None,
                cursor: None,
            },
        )
    }

    #[test]
    fn no_job_on_denied_or_mismatched_reads_and_no_refresh_side_effects() {
        let (authority, mut runtime, mut request) = fixture();
        let id = request.runtime_id.clone();
        let before = runtime.runtime_projection(&id).cloned();
        for principal in ["", "not valid"] {
            request.principal.id = principal.into();
            assert_eq!(
                authority.handle(&mut runtime, request.clone(), Channel::Remote),
                Err(SessionStatus::Denied)
            );
        }
        request.principal.id = "reader".into();
        request.expected_revision = Some(Revision(2));
        assert_eq!(
            authority.handle(&mut runtime, request.clone(), Channel::Remote),
            Err(SessionStatus::RevisionMismatch)
        );
        assert!(authority.reads.lock().unwrap().is_empty());
        request.expected_revision = None;
        let ticket = authority
            .handle(&mut runtime, request.clone(), Channel::Remote)
            .unwrap()
            .cursor;
        assert_eq!(before, runtime.runtime_projection(&id).cloned());
        request.cursor = Some(ticket.clone());
        assert_eq!(
            authority.handle(&mut runtime, request.clone(), Channel::Remote),
            Err(SessionStatus::SessionChanged)
        );
        request.expected_revision = Some(ticket.revision);
        runtime.register_runtime(id, "new", ENDPOINT).unwrap();
        assert_eq!(
            authority.handle(&mut runtime, request, Channel::Remote),
            Err(SessionStatus::RevisionMismatch)
        );
    }

    #[test]
    fn abandoned_results_are_bounded_reaped_and_never_rebound() {
        let (authority, mut runtime, request) = fixture();
        let mut first = None;
        for _ in 0..MAX_READS {
            let cursor = authority
                .handle(&mut runtime, request.clone(), Channel::Remote)
                .unwrap()
                .cursor;
            first.get_or_insert(cursor);
        }
        assert_eq!(
            authority.handle(&mut runtime, request.clone(), Channel::Remote),
            Err(SessionStatus::Busy)
        );
        let until = Instant::now() + Duration::from_secs(3);
        while authority
            .reads
            .lock()
            .unwrap()
            .values()
            .any(|p| !p.worker.is_finished())
        {
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
        for pending in authority.reads.lock().unwrap().values_mut() {
            pending.deadline = Instant::now();
        }
        authority.reap_expired();
        assert!(authority.reads.lock().unwrap().is_empty());
        let mut old = request.clone();
        old.cursor = first;
        old.expected_revision = Some(Revision(1));
        assert_eq!(
            authority.handle(&mut runtime, old, Channel::Remote),
            Err(SessionStatus::SessionChanged)
        );
        assert!(
            authority
                .handle(&mut runtime, request, Channel::Remote)
                .is_ok()
        );
    }
}
