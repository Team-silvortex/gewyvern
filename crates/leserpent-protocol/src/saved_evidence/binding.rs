//! Replay the two observations bracketing a saved export. This checks agreement
//! with the selected source, not the authenticity or freshness of a local file.
use super::{Observation, sha256, valid_id};
pub use gewyvern_capture_contract::CaptureBinding;
use leserpent_domain::{Revision, RuntimeId, bootstrap::DaemonId};
use serde::{Deserialize, Serialize};
use silvortex_bounded_io::read_bounded_utf8_regular_file;
use std::path::Path;

const RECORD_LIMIT: u64 = 8 * 1024;

/// Authority and runtime come from the Leserpent read context, not the export.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReadPoint {
    authority: DaemonId,
    runtime: RuntimeId,
    runtime_revision: String,
    capture_binding: CaptureBinding,
}

impl ReadPoint {
    pub fn new(
        authority: DaemonId,
        runtime: RuntimeId,
        revision: Revision,
        capture_binding: CaptureBinding,
    ) -> Self {
        Self {
            authority,
            runtime,
            runtime_revision: revision.0.to_string(),
            capture_binding,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReadRecord {
    schema_version: u8,
    before: ReadPoint,
    after: ReadPoint,
}

impl ReadRecord {
    pub fn new(before: ReadPoint, after: ReadPoint) -> Self {
        Self {
            schema_version: 1,
            before,
            after,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct BindingReport {
    pub expected_revision: String,
    #[serde(flatten)]
    pub check: BindingCheck,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BindingCheck {
    Consistent { generation: String },
    ExportRequired,
    MissingRecord,
    UnreadableRecord,
    InvalidRecord,
    SourceMismatch,
    RevisionMismatch,
    RunMismatch,
    GenerationMismatch,
    ExportMismatch,
}

pub(super) struct Selector<'a> {
    pub authority: &'a str,
    pub runtime: &'a str,
    pub record: Option<Expected<'a>>,
}

pub(super) struct Expected<'a> {
    pub revision: &'a str,
    path: &'a str,
}

fn valid_revision(value: &str) -> bool {
    value
        .parse::<u64>()
        .is_ok_and(|n| n != 0 && n.to_string() == value)
}

impl<'a> Selector<'a> {
    pub fn parse(id: &'a str, path: Option<&'a str>) -> Option<Self> {
        let (authority, runtime) = id.split_once('/')?;
        let (runtime, record) = match path {
            Some(path) => {
                let (runtime, revision) = runtime.split_once('@')?;
                if !valid_revision(revision) || path.is_empty() {
                    return None;
                }
                DaemonId::new(authority).ok()?;
                RuntimeId::new(runtime).ok()?;
                (runtime, Some(Expected { revision, path }))
            }
            None if valid_id(authority) && valid_id(runtime) => (runtime, None),
            None => return None,
        };
        Some(Self {
            authority,
            runtime,
            record,
        })
    }
}

impl Expected<'_> {
    pub fn check(
        &self,
        authority: &str,
        runtime: &str,
        text: &str,
        observation: &Observation,
    ) -> BindingCheck {
        if observation.facts.is_none() {
            return BindingCheck::ExportRequired;
        }
        if self.path == "-" {
            return BindingCheck::MissingRecord;
        }
        let bytes = match read_bounded_utf8_regular_file(Path::new(self.path), RECORD_LIMIT) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return BindingCheck::MissingRecord;
            }
            Err(_) => return BindingCheck::UnreadableRecord,
        };
        let Ok(record) = serde_json::from_str::<ReadRecord>(&bytes) else {
            return BindingCheck::InvalidRecord;
        };
        record.check(authority, runtime, self.revision, &observation.run_id, text)
    }
}

impl ReadRecord {
    pub(super) fn check(
        &self,
        authority: &str,
        runtime: &str,
        revision: &str,
        run: &str,
        text: &str,
    ) -> BindingCheck {
        use BindingCheck::*;
        if self.schema_version != 1 {
            return InvalidRecord;
        }
        for point in [&self.before, &self.after] {
            if !point.capture_binding.valid() || !valid_revision(&point.runtime_revision) {
                return InvalidRecord;
            }
            if point.authority.as_str() != authority || point.runtime.as_str() != runtime {
                return SourceMismatch;
            }
            if point.runtime_revision != revision {
                return RevisionMismatch;
            }
            if point.capture_binding.run_id != run {
                return RunMismatch;
            }
        }
        let a = &self.before.capture_binding;
        let b = &self.after.capture_binding;
        if a.generation != b.generation {
            return GenerationMismatch;
        }
        if a.export_sha256 != b.export_sha256 || a.export_sha256 != sha256(text) {
            return ExportMismatch;
        }
        Consistent {
            generation: a.generation.clone(),
        }
    }
}
