//! Only the daemon sees the export. Clients receive a bounded statistical
//! projection, never packet data, cgroup paths, target origins or credentials.
use super::timeline::{ClockSample, ReadWindow};
use super::{
    BindingCheck, BindingReport, CaptureSnapshot, Comparison, Export, MAX_TIMESTAMP_MS,
    Observation, ReadRecord, Source, Status, compare_sources, project_capture, status, valid_id,
};
use leserpent_domain::{CapabilitySet, Principal, Revision, RuntimeId, bootstrap::DaemonId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureReadRequest {
    pub principal: Principal,
    pub capabilities: CapabilitySet,
    pub runtime_id: RuntimeId,
    pub expected_revision: Option<Revision>,
    pub cursor: Option<CaptureCursor>,
}

/// A short-lived, single-use read on a particular daemon incarnation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureCursor {
    pub authority: DaemonId,
    pub runtime_id: RuntimeId,
    pub revision: Revision,
    pub read_id: String,
}

fn hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl CaptureCursor {
    pub fn matches(&self, runtime: &RuntimeId, expected: Option<Revision>) -> bool {
        self.revision.0 > 0
            && &self.runtime_id == runtime
            && expected.is_none_or(|revision| self.revision == revision)
            && hex(&self.read_id, 32)
            && self
                .authority
                .as_str()
                .strip_prefix("daemon-")
                .is_some_and(|id| hex(id, 32))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureReadResponse {
    pub cursor: CaptureCursor,
    /// None means the bounded read is still in progress.
    pub publication: Option<Publication>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    generation: String,
    observation: Observation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clock: Option<ClockSample>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Observed,
    Unavailable,
    Denied,
    Unsupported,
    NotRegistered,
    Busy,
    TimedOut,
    SessionChanged,
    RevisionMismatch,
    RunMismatch,
    GenerationMismatch,
    ExportMismatch,
    Invalid,
}

impl SessionStatus {
    pub fn code(self) -> &'static str {
        match self {
            Self::Denied => "capture_denied",
            Self::Unsupported => "capture_unsupported",
            Self::NotRegistered => "capture_not_registered",
            Self::Busy => "capture_busy",
            Self::TimedOut => "capture_timed_out",
            Self::SessionChanged => "capture_session_changed",
            Self::RevisionMismatch => "capture_revision_mismatch",
            Self::RunMismatch => "capture_run_mismatch",
            Self::GenerationMismatch => "capture_generation_mismatch",
            Self::ExportMismatch => "capture_export_mismatch",
            Self::Invalid => "capture_invalid",
            Self::Unavailable => "capture_unavailable",
            Self::Observed => "capture_observed",
        }
    }

    /// Keep upstream error messages out of evidence, including errors from older daemons.
    pub fn from_code(code: &str) -> Self {
        match code {
            "unauthorized" | "forbidden" | "capture_denied" => Self::Denied,
            "invalid_request" | "capture_unsupported" => Self::Unsupported,
            "capture_not_registered" => Self::NotRegistered,
            "capture_busy" => Self::Busy,
            "capture_timed_out" => Self::TimedOut,
            "capture_session_changed" => Self::SessionChanged,
            "capture_revision_mismatch" => Self::RevisionMismatch,
            "capture_run_mismatch" => Self::RunMismatch,
            "capture_generation_mismatch" => Self::GenerationMismatch,
            "capture_export_mismatch" => Self::ExportMismatch,
            "capture_invalid" => Self::Invalid,
            _ => Self::Unavailable,
        }
    }
}

impl Publication {
    pub fn from_export(
        cursor: &CaptureCursor,
        record: &ReadRecord,
        health: &CaptureSnapshot,
        bytes: &[u8],
    ) -> Result<Self, SessionStatus> {
        let text = std::str::from_utf8(bytes).map_err(|_| SessionStatus::Invalid)?;
        let export: Export = serde_json::from_str(text).map_err(|_| SessionStatus::Invalid)?;
        let checked = record.check(
            cursor.authority.as_str(),
            cursor.runtime_id.as_str(),
            &cursor.revision.0.to_string(),
            &export.capture.run_id,
            text,
        );
        let generation = match checked {
            BindingCheck::Consistent { generation } => generation,
            BindingCheck::SourceMismatch => return Err(SessionStatus::SessionChanged),
            BindingCheck::RevisionMismatch => return Err(SessionStatus::RevisionMismatch),
            BindingCheck::RunMismatch => return Err(SessionStatus::RunMismatch),
            BindingCheck::GenerationMismatch => return Err(SessionStatus::GenerationMismatch),
            BindingCheck::ExportMismatch => return Err(SessionStatus::ExportMismatch),
            _ => return Err(SessionStatus::Invalid),
        };
        if &export.capture != health {
            return Err(SessionStatus::ExportMismatch);
        }
        let observation = project_capture(export.capture, Some(export.facts), None)
            .ok_or(SessionStatus::Invalid)?;
        Ok(Self {
            generation,
            observation,
            clock: None,
        })
    }

    /// Samples bracket the verified export read, not the capture's first and last events.
    pub fn with_clock(mut self, first: Option<u64>, last: Option<u64>) -> Self {
        self.clock = first
            .zip(last)
            .map(|(first_ms, last_ms)| ClockSample { first_ms, last_ms });
        self
    }

    // Recheck the untrusted wire projection. A daemon cannot assign a local
    // cutoff or supply a precomputed verdict.
    fn valid(&self) -> Option<()> {
        fn counter(text: &str) -> Option<u64> {
            text.parse::<u64>().ok().filter(|n| n.to_string() == text)
        }
        let o = &self.observation;
        let span = o.facts.as_ref()?;
        let times = match (span.count, span.first_ms, span.last_ms) {
            (0, None, None) => true,
            (1, Some(first), Some(last)) => first == last && last <= MAX_TIMESTAMP_MS,
            (2.., Some(first), Some(last)) => first <= last && last <= MAX_TIMESTAMP_MS,
            _ => false,
        };
        let accounting = CaptureSnapshot {
            schema_version: 1,
            run_id: o.run_id.clone(),
            cgroup: String::new(), // Not transferred or used by the accounting checks.
            udp_port: o.udp_port,
            state: o.state,
            kernel: o.kernel,
            received: counter(&o.received)?,
            retained: counter(&o.retained)?,
            userspace_dropped: counter(&o.userspace_dropped)?,
            decode_rejected: counter(&o.decode_rejected)?,
            final_accounted: o.final_accounted,
            incomplete: o.incomplete,
        };
        (times
            && o.before_cutoff.is_none()
            && valid_id(&o.run_id)
            && hex(&self.generation, 32)
            && hex(&o.scope_sha256, 64)
            && accounting.valid_accounting()
            && accounting.admits_saved_window(span.count as usize))
        .then_some(())
    }
}

/// Typed handoff from an authenticated client, also used by the desktop's
/// one-shot local comparison helper. The helper never opens an endpoint.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSide {
    pub runtime_id: RuntimeId,
    pub expected_revision: Option<Revision>,
    pub response: Option<CaptureReadResponse>,
    pub failure: Option<SessionStatus>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SessionComparison {
    pub left: SessionSide,
    pub right: SessionSide,
    pub same_session: bool,
    /// Monotonic duration measured by the reader across both fresh requests.
    pub elapsed_ms: Option<u64>,
    pub since_ms: Option<u64>,
    pub rule: Option<String>,
}

impl SessionSide {
    fn clock(&self) -> Option<ClockSample> {
        self.response.as_ref()?.publication.as_ref()?.clock
    }

    fn project(self, since: Option<u64>) -> Source {
        let mut side = Source {
            authority: String::new(),
            runtime: self.runtime_id.as_str().to_owned(),
            status: Status::Invalid,
            capture: None,
            binding: None,
            session: Some(SessionStatus::Invalid),
        };
        let Some(response) = self.response else {
            if let Some(reason) = self.failure.filter(|s| *s != SessionStatus::Observed) {
                side.session = Some(reason);
                if matches!(
                    reason,
                    SessionStatus::Unavailable | SessionStatus::NotRegistered
                ) {
                    side.status = Status::Missing;
                }
            }
            return side;
        };
        let cursor = &response.cursor;
        if self.failure.is_some() || !cursor.matches(&self.runtime_id, self.expected_revision) {
            return side;
        }
        let Some(publication) = response.publication.filter(|p| p.valid().is_some()) else {
            return side;
        };
        let mut observation = publication.observation;
        observation.before_cutoff = since
            .zip(observation.facts.as_ref().and_then(|span| span.last_ms))
            .map(|(cutoff, last)| last < cutoff);
        side.status = status(Some(&observation));
        side.capture = Some(observation);
        side.authority = cursor.authority.as_str().to_owned();
        side.session = Some(SessionStatus::Observed);
        side.binding = Some(BindingReport {
            expected_revision: cursor.revision.0.to_string(),
            check: BindingCheck::Consistent {
                generation: publication.generation,
            },
        });
        side
    }
}

impl SessionComparison {
    pub fn compare(self) -> Result<Comparison, &'static str> {
        if self.since_ms.is_some_and(|t| t > MAX_TIMESTAMP_MS)
            || self.rule.as_ref().is_some_and(|path| path.is_empty())
        {
            return Err("invalid comparison options");
        }
        let window = self.elapsed_ms.and_then(|elapsed_ms| {
            Some(ReadWindow {
                elapsed_ms,
                left: self.left.clock()?,
                right: self.right.clock()?,
            })
        });
        let left = self.left.project(self.since_ms);
        let mut right = self.right.project(self.since_ms);
        if self.same_session
            && left.capture.is_some()
            && right.capture.is_some()
            && left.authority != right.authority
        {
            right.session = Some(SessionStatus::SessionChanged);
            right.status = Status::Invalid;
            right.binding = None;
            right.capture = None;
        }
        Ok(compare_sources(
            left,
            right,
            self.since_ms,
            self.rule.as_deref(),
            window,
        ))
    }
}
