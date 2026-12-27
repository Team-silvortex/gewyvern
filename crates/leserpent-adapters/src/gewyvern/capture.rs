use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{
    CaptureBinding, GewyvernTarget, GewyvernTargetCatalog, HealthDocument, MAX_HTTP_BODY_BYTES,
    MetaDocument, SecretStore, get_json,
};
use leserpent_domain::{
    Revision, RuntimeId, RuntimeProjection, bootstrap::DaemonId,
    canonical_runtime_endpoint_identity,
};
use leserpent_protocol::saved_evidence::{
    CaptureSnapshot, ReadPoint, ReadRecord,
    session::{CaptureCursor, Publication, SessionStatus},
};
use serde::{Deserialize, Deserializer};

const MIXED: &str = "Gewyvern capture snapshot changed or is inconsistent";

// A clock is a hint, not a binding. A malformed hint disables calibration only.
pub(super) fn optional_clock<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_u64())
}

// Only absence means legacy metadata. A present null or malformed stamp is an error.
pub(super) fn present_binding<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<CaptureBinding>, D::Error> {
    CaptureBinding::deserialize(deserializer).map(Some)
}

pub(super) fn coherent_binding<'a>(
    health: &'a HealthDocument,
    meta: &MetaDocument,
) -> Result<Option<&'a CaptureBinding>, &'static str> {
    if meta
        .updated_unix_ms
        .is_some_and(|t| t != health.updated_unix_ms)
        || meta
            .kind
            .as_ref()
            .is_some_and(|k| Some(k) != health.kind.as_ref())
        || health.capture_binding != meta.capture_binding
    {
        return Err(MIXED);
    }
    let Some(binding) = &health.capture_binding else {
        return Ok(None);
    };
    if !binding.valid()
        || !health.ok
        || !health.has_snapshot
        || health.kind.as_deref() != Some("single")
        || meta.kind.is_none()
        || meta.updated_unix_ms.is_none()
        || meta.target_count != Some(1)
        || !meta.has_export_json
        || !health
            .capture
            .as_ref()
            .is_some_and(|s| s.run_id == binding.run_id && s.valid_accounting())
    {
        return Err(MIXED);
    }
    Ok(Some(binding))
}

/// Project an already authorized read. Call independently on both sides of an
/// export read, re-resolving the registration each time. Performs no I/O.
pub fn capture_read_point(
    authority: &DaemonId,
    runtime: &RuntimeProjection,
    health: &[u8],
    meta: &[u8],
) -> Result<ReadPoint, &'static str> {
    let (health, meta) = documents(health, meta)?;
    project_point(authority, &runtime.id, runtime.revision, health, meta)
        .map(|(point, _)| point)
        .map_err(|status| match status {
            SessionStatus::Unsupported | SessionStatus::Unavailable => {
                "no Gewyvern capture binding"
            }
            _ => MIXED,
        })
}

fn documents(health: &[u8], meta: &[u8]) -> Result<(HealthDocument, MetaDocument), &'static str> {
    if health.len() > MAX_HTTP_BODY_BYTES || meta.len() > MAX_HTTP_BODY_BYTES {
        return Err("Gewyvern capture metadata exceeds the status read limit");
    }
    Ok((
        serde_json::from_slice(health).map_err(|_| "invalid Gewyvern capture health")?,
        serde_json::from_slice(meta).map_err(|_| "invalid Gewyvern capture metadata")?,
    ))
}

fn project_point(
    authority: &DaemonId,
    runtime: &RuntimeId,
    revision: Revision,
    health: HealthDocument,
    meta: MetaDocument,
) -> Result<(ReadPoint, CaptureSnapshot), SessionStatus> {
    let binding = coherent_binding(&health, &meta)
        .map_err(|_| match (&health.capture_binding, &meta.capture_binding) {
            (Some(a), Some(b)) if a.run_id != b.run_id => SessionStatus::RunMismatch,
            (Some(a), Some(b)) if a.generation != b.generation => SessionStatus::GenerationMismatch,
            (Some(a), Some(b)) if a.export_sha256 != b.export_sha256 => {
                SessionStatus::ExportMismatch
            }
            (Some(a), _)
                if health
                    .capture
                    .as_ref()
                    .is_some_and(|s| a.run_id != s.run_id) =>
            {
                SessionStatus::RunMismatch
            }
            _ => SessionStatus::Invalid,
        })?
        .ok_or(if health.has_snapshot {
            SessionStatus::Unsupported
        } else {
            SessionStatus::Unavailable
        })?;
    let point = ReadPoint::new(
        authority.clone(),
        runtime.clone(),
        revision,
        binding.clone(),
    );
    Ok((point, health.capture.ok_or(SessionStatus::Invalid)?))
}

pub(super) const EXPORT_PATH: &str = "/v1/latest/export.json";
pub(super) const MAX_EXPORT_BYTES: usize = 512 * 1024;

/// Bound to one registration, not just an origin. Even re-registering the
/// same URL (for example with another CA) invalidates the in-flight read.
#[derive(Clone)]
pub struct CaptureReader {
    catalog: GewyvernTargetCatalog,
    target: Arc<GewyvernTarget>,
    cursor: CaptureCursor,
}

impl CaptureReader {
    pub fn resolve(
        catalog: &GewyvernTargetCatalog,
        runtime: &RuntimeProjection,
        cursor: CaptureCursor,
    ) -> Result<Self, SessionStatus> {
        let target = catalog
            .target(runtime.id.as_str())
            .map_err(|_| SessionStatus::Unavailable)?
            .ok_or(SessionStatus::NotRegistered)?;
        if !cursor.matches(&runtime.id, Some(runtime.revision))
            || canonical_runtime_endpoint_identity(&target.origin())
                != canonical_runtime_endpoint_identity(&runtime.endpoint)
        {
            return Err(SessionStatus::RevisionMismatch);
        }
        Ok(Self {
            catalog: catalog.clone(),
            target,
            cursor,
        })
    }

    pub fn cursor(&self) -> &CaptureCursor {
        &self.cursor
    }

    pub fn check_registration(&self) -> Result<(), SessionStatus> {
        let current = self
            .catalog
            .target(self.cursor.runtime_id.as_str())
            .map_err(|_| SessionStatus::Unavailable)?;
        if !current.is_some_and(|target| Arc::ptr_eq(&self.target, &target)) {
            return Err(SessionStatus::RevisionMismatch);
        }
        Ok(())
    }

    pub fn read(&self, secrets: &dyn SecretStore) -> Result<Publication, SessionStatus> {
        let deadline = Instant::now() + Duration::from_secs(3);
        let get = |path| {
            self.check_registration()?;
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
                .ok_or(SessionStatus::TimedOut)?;
            let response = get_json(&self.target, secrets, path, remaining);
            if Instant::now() >= deadline {
                return Err(SessionStatus::TimedOut);
            }
            let response = response.map_err(|_| SessionStatus::Unavailable)?;
            match response.status {
                200 => Ok(response.body),
                401 | 403 => Err(SessionStatus::Denied),
                _ => Err(SessionStatus::Unavailable),
            }
        };
        let point = || {
            let (health, meta) = documents(&get("/health")?, &get("/v1/latest/meta")?)
                .map_err(|_| SessionStatus::Invalid)?;
            let clock = health.capture_clock_ms;
            project_point(
                &self.cursor.authority,
                &self.cursor.runtime_id,
                self.cursor.revision,
                health,
                meta,
            )
            .map(|(point, snapshot)| (point, snapshot, clock))
        };
        let (before, snapshot, first_ms) = point()?;
        let bytes = get(EXPORT_PATH)?;
        let (after, latest, last_ms) = point()?;
        self.check_registration()?;
        let publication = Publication::from_export(
            &self.cursor,
            &ReadRecord::new(before, after),
            &snapshot,
            &bytes,
        )?;
        if latest != snapshot {
            return Err(SessionStatus::ExportMismatch);
        }
        Ok(publication.with_clock(first_ms, last_ms))
    }
}

#[cfg(test)]
mod tests;
