//! Read-only HTTP/1.1 evidence. A status prefix is not a framed response,
//! and a framed response is not by itself a completed request.
pub mod metrics;
mod policy;
use policy::{ResponseCounts, Stage};
mod progress;
mod summary_check;
mod timing;

use gewyvern_evidence::observations::{Object, bounded, named, values};
use gewyvern_evidence::tcp::{BIDIRECTIONAL, INGRESS, Input, MAP_CAPACITY, Sockets};
use gewyvern_evidence::{Assessment, TcpCounters, scope_id};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
use progress::Progress;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
pub use summary_check::SummaryCheck;

pub const MAX_REPORT_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
pub enum Source {
    #[serde(rename = "http11_first_response_status")]
    Prefix,
    #[serde(rename = "http11_response_sequence")]
    Sequence,
    #[serde(rename = "http11_request_timing")]
    Timing,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    TooLarge,
    InvalidReport,
    InvalidConnection(usize),
    InconsistentCoverage,
    TimingRequired,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u8,
    pub kind: &'static str,
    pub source_kind: Source,
    pub assessment: Assessment,
    pub scope_sha256: String,
    pub remote_tcp_port: u16,
    pub incomplete: bool,
    pub counters: TcpCounters,
    pub connections: usize,
    pub by_outcome: BTreeMap<String, usize>,
    pub gap_connection_indexes: Vec<usize>,
    /// Timing rows where pairing was suppressed, not a count of missing requests.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub withheld_connection_indexes: Vec<usize>,
    pub verified_prefixes: usize,
    pub interim_responses: usize,
    pub final_responses: usize,
    pub by_status: BTreeMap<u16, usize>,
    /// Same order as the source connections. Only validated, named fields,
    /// never the original connection identifiers or derived narratives.
    pub observations: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing_summary: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary_check: Option<SummaryCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_check: Option<CompletionCheck>,
}

#[derive(Deserialize)]
struct Header {
    kind: Source,
    #[serde(default, with = "named")]
    timing_window: Option<Window>,
    #[serde(default, with = "named")]
    timing_summary: Option<summary_check::SavedTiming>,
    #[serde(default, with = "named")]
    lifetime_summary: Option<summary_check::Lifetime>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    mode: String,
    frames_per_direction: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Prefix {
    #[serde(skip_serializing)]
    socket_cookie: String,
    #[serde(skip_serializing)]
    local_port: u16,
    outcome: String,
    prefix_segments: u64,
    #[serde(deserialize_with = "nullable")]
    status: Option<u16>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sequence {
    #[serde(skip_serializing)]
    socket_cookie: String,
    #[serde(skip_serializing)]
    local_port: u16,
    outcome: String,
    server_payload_segments: u32,
    #[serde(deserialize_with = "values::<_, _, 32>")]
    statuses: Vec<u16>,
    #[serde(default, with = "named", skip_serializing_if = "Option::is_none")]
    body_progress: Option<Progress>,
}

// A present null (pending) differs from a missing observation field.
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

fn withheld(outcome: &str) -> bool {
    matches!(
        outcome,
        "conflicting" | "sequence_discontinuity" | "invalid_map_record"
    )
}

fn stopped(outcome: &str) -> bool {
    matches!(
        outcome,
        "malformed_frame"
            | "unsupported_framing"
            | "limit_reached"
            | "segment_budget_exhausted"
            | "read_failure"
            | "unmatched_response"
    )
}

fn interim(code: u16) -> bool {
    (100..200).contains(&code) && code != 101
}

impl Prefix {
    fn valid(&self) -> bool {
        match self.outcome.as_str() {
            "verified_prefix" => self.prefix_segments > 0 && matches!(self.status, Some(100..=599)),
            "not_http11" | "incomplete_prefix" | "conflicting" => self.status.is_none(),
            _ => false,
        }
    }
}

impl Sequence {
    fn valid(&self) -> bool {
        let outcome = self.outcome.as_str();
        if self
            .statuses
            .iter()
            .any(|&s| !(100..=599).contains(&s) || s == 101)
            || (!self.statuses.is_empty() && self.server_payload_segments == 0)
            || !Progress::response(self.body_progress.as_ref(), outcome)
        {
            return false;
        }
        let last = self.statuses.last().copied();
        match outcome {
            "framed" => matches!(last, Some(200..=599)),
            "close_delimited" => {
                matches!(last, Some(200..=599)) && !matches!(last, Some(204 | 304))
            }
            "awaiting_final" => last.is_some_and(interim),
            "partial_response" | "awaiting_eof" | "reset_before_eof" => self.statuses.len() < 32,
            _ if withheld(outcome) => self.statuses.is_empty(),
            _ => stopped(outcome),
        }
    }
}

impl Report {
    // Only timing mode retains FIFO pairs. The index supplied by another
    // observer is socket-absolute, not an offset in the rolling window.
    #[doc(hidden)]
    pub fn retained_transaction(
        &self,
        connection: usize,
        absolute: u64,
    ) -> Option<(usize, &str, Option<u16>)> {
        let row = self.observations.get(connection)?;
        let first = row
            .get("first_transaction_index")
            .map_or(Some(0), Value::as_u64)?;
        let index = usize::try_from(absolute.checked_sub(first)?).ok()?;
        let tx = row.get("transactions")?.get(index)?;
        let code = tx.get("status")?;
        let status = if code.is_null() {
            None
        } else {
            Some(u16::try_from(code.as_u64()?).ok()?)
        };
        Some((index, tx.get("method")?.as_str()?, status))
    }

    fn record(&mut self, row: &impl Serialize, outcome: &str) -> Result<(), InputError> {
        *self.by_outcome.entry(outcome.to_owned()).or_default() += 1;
        if policy::compiled().gap(outcome) {
            self.gap_connection_indexes.push(self.observations.len());
        }
        self.observations
            .push(serde_json::to_value(row).map_err(|_| InputError::InvalidReport)?);
        Ok(())
    }

    fn finish(mut self, counts: ResponseCounts) -> Result<Self, InputError> {
        self.verified_prefixes = counts.verified_prefixes;
        self.interim_responses = counts.interim_responses;
        self.final_responses = counts.final_responses;
        self.by_status = counts.by_status;
        let gaps =
            self.counters != TcpCounters::default() || !self.gap_connection_indexes.is_empty();
        if self.incomplete != gaps {
            return Err(InputError::InconsistentCoverage);
        }
        self.assessment = Assessment::from_coverage(!self.by_status.is_empty(), gaps);
        Ok(self)
    }
}

fn decode<T: DeserializeOwned>(text: &str, source: Source) -> Result<(Report, Vec<T>), InputError> {
    let input = Input::<T>::decode(text).ok_or(InputError::InvalidReport)?;
    let timing = source == Source::Timing;
    if input.scope != if timing { BIDIRECTIONAL } else { INGRESS } {
        return Err(InputError::InvalidReport);
    }
    let report = Report {
        schema_version: 1,
        kind: "http_evidence",
        source_kind: source,
        assessment: Assessment::NoObservations,
        scope_sha256: scope_id(&input.cgroup).ok_or(InputError::InvalidReport)?,
        remote_tcp_port: input.remote_tcp_port,
        incomplete: input.incomplete,
        counters: input.counters,
        connections: input.connections.len(),
        by_outcome: BTreeMap::new(),
        gap_connection_indexes: Vec::new(),
        withheld_connection_indexes: Vec::new(),
        verified_prefixes: 0,
        interim_responses: 0,
        final_responses: 0,
        by_status: BTreeMap::new(),
        observations: Vec::with_capacity(input.connections.len()),
        timing_summary: None,
        summary_check: None,
        completion_check: None,
    };
    Ok((report, input.connections))
}

/// Compare a separate client count for the same observation window. Use
/// only recomputed counts, never totals claimed by the saved document.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    let mut report = diagnose(text)?;
    let timing = report
        .timing_summary
        .as_ref()
        .ok_or(InputError::TimingRequired)?;
    let observed_completed = match timing.get("rolling_window") {
        Some(window) => &window["observed_completed_requests"],
        None => &timing["completed_requests"],
    }
    .as_u64()
    .ok_or(InputError::InvalidReport)?;
    report.completion_check = Some(CompletionCheck::compare(
        client_completed,
        observed_completed,
        &mut report.assessment,
    ));
    Ok(report)
}

/// Read a single capture-http-status JSON report without attaching, opening
/// sockets, or trusting timing_summary or lifetime_summary as observations.
pub fn diagnose(text: &str) -> Result<Report, InputError> {
    if text.len() as u64 > MAX_REPORT_BYTES {
        return Err(InputError::TooLarge);
    }
    // Select the schema without buffering an untyped connection tree, even
    // when the producer placed "kind" after "connections" in the object.
    let Object(header) =
        serde_json::from_str::<Object<Header>>(text).map_err(|_| InputError::InvalidReport)?;
    if header.timing_window.as_ref().is_some_and(|w| {
        header.kind != Source::Timing || w.mode != "rolling" || w.frames_per_direction != 8
    }) {
        return Err(InputError::InvalidReport);
    }
    let mut sockets = Sockets::default();
    let mut counts = ResponseCounts::default();
    match header.kind {
        Source::Prefix => {
            let (mut report, rows) = decode::<Prefix>(text, header.kind)?;
            for (i, row) in rows.into_iter().enumerate() {
                if sockets
                    .register(&row.socket_cookie, row.local_port)
                    .is_none()
                    || !row.valid()
                {
                    return Err(InputError::InvalidConnection(i));
                }
                if let Some(code) = row.status {
                    counts.record(Stage::Prefix, code);
                }
                report.record(&row, &row.outcome)?;
            }
            report.finish(counts)
        }
        Source::Sequence => {
            let (mut report, rows) = decode::<Sequence>(text, header.kind)?;
            for (i, row) in rows.into_iter().enumerate() {
                if sockets
                    .register(&row.socket_cookie, row.local_port)
                    .is_none()
                    || !row.valid()
                {
                    return Err(InputError::InvalidConnection(i));
                }
                for &code in &row.statuses {
                    counts.response(code);
                }
                report.record(&row, &row.outcome)?;
            }
            report.finish(counts)
        }
        Source::Timing => {
            let mut report = timing::diagnose(text, header.timing_window.is_some())?;
            SummaryCheck::apply(&mut report, header.timing_summary, header.lifetime_summary);
            Ok(report)
        }
    }
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
