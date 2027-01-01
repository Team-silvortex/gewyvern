//! Saved RESP2 observations. A frame is not necessarily a command reply:
//! an unsolicited array and a command result may look identical.
mod framing;
mod policy;
mod timing;

use gewyvern_evidence::observations::{bounded_map, named, present};
use gewyvern_evidence::tcp::{BIDIRECTIONAL, INGRESS, Input, MAP_CAPACITY, Sockets};
use gewyvern_evidence::{Assessment, TcpCounters, scope_id};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
mod reply;
pub use policy::ReplyCounts;
use policy::{Policy, State};
pub use reply::Reply;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
pub use timing::{Association, Distribution, Timing, TimingSummary};
use timing::{SavedTiming, Timings};

pub const MAX_REPORT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ERRORS: usize = 32;
const MAX_REPLIES: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    TooLarge,
    InvalidReport,
    InvalidConnection(usize),
    InvalidTiming(usize),
    InconsistentCoverage,
    TimingRequired,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u8,
    pub kind: &'static str,
    pub source_kind: String,
    pub assessment: Assessment,
    pub scope_sha256: String,
    pub remote_tcp_port: u16,
    pub incomplete: bool,
    pub counters: TcpCounters,
    pub connections: usize,
    pub by_outcome: BTreeMap<String, usize>,
    pub gap_connection_indexes: Vec<usize>,
    pub replies: ReplyCounts,
    pub error_examples: Vec<ErrorExample>,
    pub batched_connection_indexes: Vec<usize>,
    pub max_replies_per_segment: u32,
    pub observations: Vec<Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing_summary: Option<TimingSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_check: Option<CompletionCheck>,
}

#[derive(Debug, Serialize)]
pub struct ErrorExample {
    pub connection_index: usize,
    pub reply_index: usize,
    pub location: &'static str,
    pub error_frames: u32,
}

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_payload_segments: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_replies_per_segment: Option<u32>,
    pub replies: Vec<ReplyView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<Timing>,
}

#[derive(Debug, Serialize)]
pub struct ReplyView {
    pub reply_index: usize,
    #[serde(flatten)]
    pub reply: Reply,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<Association>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    #[serde(rename = "type")]
    kind: State,
    #[serde(default, with = "present")]
    bytes: Option<u32>,
    #[serde(default, with = "present")]
    elements: Option<u32>,
    #[serde(default, with = "present")]
    error_frames: Option<u32>,
}

type Observed = (State, Reply);

fn replies<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Observed>, D::Error> {
    bounded_map::<_, Frame, _, MAX_REPLIES>(d, |_, f| {
        let reply = match (f.kind, f.bytes, f.elements, f.error_frames) {
            (State::SimpleString, None, None, None) => Reply::SimpleString,
            (State::Error, None, None, None) => Reply::Error,
            (State::Integer, None, None, None) => Reply::Integer,
            (State::BulkString, Some(n), None, None) => Reply::bulk(n)?,
            (State::NullBulk, None, None, None) => Reply::NullBulk,
            (State::Array, None, Some(n), errors) => Reply::array(n, errors)?,
            (State::NullArray, None, None, None) => Reply::NullArray,
            _ => return None,
        };
        Some((f.kind, reply))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connection {
    socket_cookie: String,
    local_port: u16,
    outcome: String,
    #[serde(default, with = "present")]
    server_payload_segments: Option<u32>,
    #[serde(default, with = "present")]
    max_replies_per_segment: Option<u32>,
    #[serde(deserialize_with = "replies")]
    replies: Vec<Observed>,
    #[serde(default, with = "named")]
    timing: Option<SavedTiming>,
}

impl Report {
    fn count(
        &mut self,
        policy: &Policy,
        connection_index: usize,
        reply_index: usize,
        (shape, reply): Observed,
    ) {
        let counts = &mut self.replies;
        counts.top_level += 1;
        let (size, example) = match reply {
            Reply::Error => (None, Some(("top_level", 1))),
            Reply::BulkString { bytes } => {
                counts.bulk_bytes += u64::from(bytes);
                (Some(bytes), None)
            }
            Reply::Array {
                elements,
                error_frames,
            } => {
                counts.arrays_without_error_count += usize::from(error_frames.is_none());
                counts.array_error_frames = counts
                    .array_error_frames
                    .zip(error_frames)
                    .map(|(sum, n)| sum + n as usize);
                (
                    Some(elements),
                    error_frames
                        .filter(|&n| n != 0)
                        .map(|n| ("inside_array", n)),
                )
            }
            _ => (None, None),
        };
        counts.apply(policy.summary(shape, size.map(u64::from)));
        if self.error_examples.len() < MAX_ERRORS
            && let Some((location, error_frames)) = example
        {
            self.error_examples.push(ErrorExample {
                connection_index,
                reply_index,
                location,
                error_frames,
            });
        }
    }
}

/// Read a single capture-redis-resp report. Never reconstruct a command
/// from a reply's position, byte length, or the contents of a bulk value.
pub fn diagnose(text: &str) -> Result<Report, InputError> {
    read(text, policy::compiled())
}

/// Count isolated pairs, not reply frames. Even when totals agree, an
/// unpaired row prevents reconciling the whole timing window.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    let mut report = diagnose(text)?;
    let summary = report
        .timing_summary
        .as_ref()
        .ok_or(InputError::TimingRequired)?;
    if !summary.unavailable_connection_indexes.is_empty() {
        report.assessment = Assessment::Gaps;
    }
    report.completion_check = Some(CompletionCheck::compare(
        client_completed,
        summary.elapsed_ns.samples as u64,
        &mut report.assessment,
    ));
    Ok(report)
}

fn read(text: &str, policy: &Policy) -> Result<Report, InputError> {
    if text.len() as u64 > MAX_REPORT_BYTES {
        return Err(InputError::TooLarge);
    }
    let input = Input::<Connection>::decode(text).ok_or(InputError::InvalidReport)?;
    let timed = match (input.kind.as_str(), input.scope.as_str()) {
        ("redis_resp2_reply_frames", INGRESS) => false,
        ("redis_resp2_request_timing", BIDIRECTIONAL) => true,
        _ => return Err(InputError::InvalidReport),
    };
    let loss = input.counters != TcpCounters::default();
    let mut report = Report {
        schema_version: 1,
        kind: "redis_evidence",
        source_kind: input.kind,
        assessment: Assessment::NoObservations,
        scope_sha256: scope_id(&input.cgroup).ok_or(InputError::InvalidReport)?,
        remote_tcp_port: input.remote_tcp_port,
        incomplete: input.incomplete,
        counters: input.counters,
        connections: input.connections.len(),
        by_outcome: BTreeMap::new(),
        gap_connection_indexes: Vec::new(),
        batched_connection_indexes: Vec::new(),
        max_replies_per_segment: 0,
        error_examples: Vec::new(),
        replies: ReplyCounts {
            array_error_frames: Some(0),
            ..ReplyCounts::default()
        },
        observations: Vec::with_capacity(input.connections.len()),
        timing_summary: None,
        completion_check: None,
    };
    let mut sockets = Sockets::default();
    let mut timings = Timings::default();
    for (i, mut row) in input.connections.into_iter().enumerate() {
        if sockets
            .register(&row.socket_cookie, row.local_port)
            .is_none()
            || !row.valid_frames(timed)
        {
            return Err(InputError::InvalidConnection(i));
        }
        let coverage = timings
            .validate(policy, i, &mut row, timed, loss)
            .ok_or(InputError::InvalidTiming(i))?;
        *report.by_outcome.entry(row.outcome.clone()).or_default() += 1;
        if row.outcome != "framed" || coverage.missing_client {
            report.gap_connection_indexes.push(i);
        }
        if row.outcome == "framed"
            && let Some(batch) = row.max_replies_per_segment
        {
            report.max_replies_per_segment = report.max_replies_per_segment.max(batch);
            if batch > 1 {
                report.batched_connection_indexes.push(i);
            }
        }
        let mut samples = coverage.samples.into_iter();
        let mut replies = Vec::with_capacity(row.replies.len());
        for (j, frame @ (_, reply)) in row.replies.into_iter().enumerate() {
            report.count(policy, i, j, frame);
            let request = samples.next().map(|s| Association {
                command: s.command,
                elapsed_ns: s.elapsed_ns,
            });
            replies.push(ReplyView {
                reply_index: j,
                reply,
                request,
            });
        }
        report.observations.push(Observation {
            outcome: row.outcome,
            server_payload_segments: row.server_payload_segments,
            max_replies_per_segment: row.max_replies_per_segment,
            replies,
            timing: coverage.timing,
        });
    }
    let definite_gap = loss || !report.gap_connection_indexes.is_empty();
    if !timings.valid_coverage(definite_gap, report.incomplete) {
        return Err(InputError::InconsistentCoverage);
    }
    if timed {
        report.timing_summary = Some(timings.summary(&report));
    }
    let gaps = report.incomplete || report.replies.arrays_without_error_count != 0;
    report.assessment = Assessment::from_coverage(report.replies.top_level != 0, gaps);
    Ok(report)
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
