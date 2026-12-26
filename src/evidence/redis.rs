//! Saved RESP2 observations. A frame is not necessarily a command reply:
//! an unsolicited array and a command result may look identical.
mod framing;
mod timing;

use super::tcp::{BIDIRECTIONAL, INGRESS, Input, MAP_CAPACITY, Sockets, named, present};
use super::{Assessment, TcpCounters, scope_id};
use crate::export::observations::bounded_map;
pub use crate::live_capture::resp2::Reply;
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
}

#[derive(Debug, Default, Serialize)]
pub struct ReplyCounts {
    pub top_level: usize,
    pub simple_strings: usize,
    pub errors: usize,
    pub integers: usize,
    pub bulk_strings: usize,
    pub bulk_bytes: u64,
    pub zero_byte_bulk: usize,
    pub null_bulk: usize,
    pub arrays: usize,
    pub empty_arrays: usize,
    pub null_arrays: usize,
    pub array_error_frames: Option<usize>,
    pub arrays_without_error_count: usize,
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
    kind: String,
    #[serde(default, deserialize_with = "present")]
    bytes: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    elements: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    error_frames: Option<u32>,
}

fn replies<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Reply>, D::Error> {
    bounded_map::<_, Frame, _, MAX_REPLIES>(d, |_, f| {
        match (f.kind.as_str(), f.bytes, f.elements, f.error_frames) {
            ("simple_string", None, None, None) => Some(Reply::SimpleString),
            ("error", None, None, None) => Some(Reply::Error),
            ("integer", None, None, None) => Some(Reply::Integer),
            ("bulk_string", Some(n), None, None) => Reply::bulk(n),
            ("null_bulk", None, None, None) => Some(Reply::NullBulk),
            ("array", None, Some(n), errors) => Reply::array(n, errors),
            ("null_array", None, None, None) => Some(Reply::NullArray),
            _ => None,
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connection {
    socket_cookie: String,
    local_port: u16,
    outcome: String,
    #[serde(default, deserialize_with = "present")]
    server_payload_segments: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    max_replies_per_segment: Option<u32>,
    #[serde(deserialize_with = "replies")]
    replies: Vec<Reply>,
    #[serde(default, deserialize_with = "named")]
    timing: Option<SavedTiming>,
}

impl Report {
    fn count(&mut self, connection_index: usize, reply_index: usize, reply: Reply) {
        let counts = &mut self.replies;
        counts.top_level += 1;
        let mut example = None;
        match reply {
            Reply::SimpleString => counts.simple_strings += 1,
            Reply::Error => {
                counts.errors += 1;
                example = Some(("top_level", 1));
            }
            Reply::Integer => counts.integers += 1,
            Reply::BulkString { bytes } => {
                counts.bulk_strings += 1;
                counts.bulk_bytes += u64::from(bytes);
                counts.zero_byte_bulk += usize::from(bytes == 0);
            }
            Reply::NullBulk => counts.null_bulk += 1,
            Reply::NullArray => counts.null_arrays += 1,
            Reply::Array {
                elements,
                error_frames,
            } => {
                counts.arrays += 1;
                counts.empty_arrays += usize::from(elements == 0);
                if let Some(n) = error_frames {
                    counts.array_error_frames =
                        counts.array_error_frames.map(|sum| sum + n as usize);
                    if n != 0 {
                        example = Some(("inside_array", n));
                    }
                } else {
                    counts.arrays_without_error_count += 1;
                    counts.array_error_frames = None;
                }
            }
        }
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
            .validate(i, &mut row, timed, loss)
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
        let mut replies = Vec::with_capacity(row.replies.len());
        for (j, reply) in row.replies.into_iter().enumerate() {
            report.count(i, j, reply);
            let request = coverage
                .samples
                .get(j)
                .map(|sample| timings.record(i, j, reply, sample));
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
        report.timing_summary = Some(timings.summary(report.replies.top_level));
    }
    report.assessment = if report.incomplete || report.replies.arrays_without_error_count != 0 {
        Assessment::Gaps
    } else if report.replies.top_level == 0 {
        Assessment::NoObservations
    } else {
        Assessment::Observed
    };
    Ok(report)
}
