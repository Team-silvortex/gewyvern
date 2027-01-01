//! Saved framed observations have two distinct sources. Never supplement
//! missing request tags or status flags with a saved summary.
pub mod ordered;
mod report;

use super::tcp::{INGRESS, Input, Sockets};
use super::{TcpCounters, scope_id};
use crate::observations::{Object, bounded, present};
pub use report::{Connection, EventLog, Report};
use serde::{Deserialize, de::DeserializeOwned};

pub const MAX_REPORT_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_CONNECTIONS: usize = 64;
pub const MAX_EVENTS: usize = 256;

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    TooLarge,
    InvalidReport,
    InvalidConnection(usize),
    InvalidEvent(usize, usize),
    InconsistentCoverage,
    OrderedTraceRequired,
}

#[derive(Deserialize)]
struct Header {
    kind: String,
}

pub fn source_kind(text: &str) -> Result<String, InputError> {
    source_kind_with_limit(text, MAX_REPORT_BYTES)
}

pub fn check_size(text: &str, limit: u64) -> Result<(), InputError> {
    if text.len() as u64 > limit {
        return Err(InputError::TooLarge);
    }
    Ok(())
}

pub fn source_kind_with_limit(text: &str, limit: u64) -> Result<String, InputError> {
    check_size(text, limit)?;
    let Object(header) =
        serde_json::from_str::<Object<Header>>(text).map_err(|_| InputError::InvalidReport)?;
    Ok(header.kind)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "E: Deserialize<'de>"))]
pub struct BackendRow<E> {
    socket_cookie: String,
    local_port: u16,
    pub outcome: String,
    pub server_payload_segments: u32,
    #[serde(default, with = "present")]
    pub max_replies_per_segment: Option<u32>,
    #[serde(deserialize_with = "bounded::<_, _, 32>")]
    pub events: Vec<E>,
}

// MySQL and MQTT expose the greeting as a frame. Core NATS requires
// INFO for alignment but exports only subsequent MSG/HMSG deliveries.
#[derive(Clone, Copy)]
pub enum Layout {
    Boundary,
    Greeting,
    SilentGreeting,
    FrameBatches,
}

impl<E> BackendRow<E> {
    fn consistent(&self, layout: Layout) -> bool {
        let empty = self.events.is_empty();
        let payload = self.server_payload_segments != 0;
        if self.max_replies_per_segment.is_some() != matches!(layout, Layout::FrameBatches) {
            return false;
        }
        match self.outcome.as_str() {
            "framed" if matches!(layout, Layout::Greeting) => !empty && payload,
            "framed" if matches!(layout, Layout::SilentGreeting) => payload,
            "framed" => empty || payload,
            "partial_frame" if matches!(layout, Layout::Greeting | Layout::SilentGreeting) => empty,
            "invalid_map_record" | "conflicting" | "sequence_discontinuity" => empty,
            "partial_frame"
            | "malformed_frame"
            | "unsupported_type"
            | "limit_reached"
            | "segment_budget_exhausted"
            | "read_failure" => empty && payload,
            _ => false,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "Row: Deserialize<'de>"))]
struct Exchange<Row> {
    schema_version: u8,
    kind: String,
    #[serde(deserialize_with = "bounded::<_, _, MAX_CONNECTIONS>")]
    connections: Vec<Row>,
}

/// Ordered traces with no connection metadata share this strict shape.
/// Per-connection options (e.g. SMTP PIPELINING) require their own row.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "E: Deserialize<'de>"))]
pub struct Events<E> {
    #[serde(deserialize_with = "bounded::<_, _, MAX_EVENTS>")]
    pub events: Vec<E>,
}

/// Project one validated row without losing its original positions. A missing
/// projection is malformed input, never a reason to skip or renumber an event.
pub fn map_events<T, U>(
    connection: usize,
    events: impl IntoIterator<Item = T, IntoIter: ExactSizeIterator>,
    mut project: impl FnMut(usize, T) -> Option<U>,
) -> Result<Vec<U>, InputError> {
    let events = events.into_iter();
    let mut mapped = Vec::with_capacity(events.len());
    for (index, event) in events.enumerate() {
        mapped.push(project(index, event).ok_or(InputError::InvalidEvent(connection, index))?);
    }
    Ok(mapped)
}

pub fn trace_rows<Row: DeserializeOwned>(
    text: &str,
    expected: &str,
) -> Result<Vec<Row>, InputError> {
    check_size(text, MAX_REPORT_BYTES)?;
    let Object(trace) = serde_json::from_str::<Object<Exchange<Row>>>(text)
        .map_err(|_| InputError::InvalidReport)?;
    if trace.schema_version != 1 || trace.kind != expected {
        return Err(InputError::InvalidReport);
    }
    Ok(trace.connections)
}

/// Only validated, redacted capture metadata crosses into report assembly.
/// Directional readers can normalize their rows without owning a partial report.
pub struct Capture {
    source: &'static str,
    scope_sha256: String,
    port: u16,
    counters: TcpCounters,
    incomplete: bool,
}

impl Capture {
    pub fn directional<T: DeserializeOwned>(
        text: &str,
        source: &'static str,
        scope: &str,
    ) -> Result<(Self, Vec<T>), InputError> {
        let saved = Input::decode(text).ok_or(InputError::InvalidReport)?;
        if saved.kind != source || saved.scope != scope {
            return Err(InputError::InvalidReport);
        }
        Self::split(source, saved)
    }

    fn split<T>(source: &'static str, saved: Input<T>) -> Result<(Self, Vec<T>), InputError> {
        let capture = Self {
            source,
            scope_sha256: scope_id(&saved.cgroup).ok_or(InputError::InvalidReport)?,
            port: saved.remote_tcp_port,
            counters: saved.counters,
            incomplete: saved.incomplete,
        };
        Ok((capture, saved.connections))
    }
}

pub enum Source<E, Row> {
    Backend(Capture, Vec<BackendRow<E>>),
    Trace(Vec<Row>),
}

impl<E, Row: DeserializeOwned> Source<E, Row> {
    // Decode once per report, outside the per-protocol transaction scanner.
    #[inline(never)]
    pub fn decode<'de>(
        text: &'de str,
        backend: &'static str,
        exchange: &str,
        layout: Layout,
    ) -> Result<Self, InputError>
    where
        E: Deserialize<'de>,
    {
        let kind = source_kind(text)?;
        if kind == exchange {
            return trace_rows(text, exchange).map(Self::Trace);
        }
        if kind != backend {
            return Err(InputError::InvalidReport);
        }
        let saved = Input::<BackendRow<E>>::decode(text).ok_or(InputError::InvalidReport)?;
        if saved.scope != INGRESS || saved.kind != backend {
            return Err(InputError::InvalidReport);
        }
        let mut sockets = Sockets::default();
        let mut incomplete = saved.counters != TcpCounters::default();
        for (index, row) in saved.connections.iter().enumerate() {
            if sockets
                .register(&row.socket_cookie, row.local_port)
                .is_none()
                || !row.consistent(layout)
            {
                return Err(InputError::InvalidConnection(index));
            }
            incomplete |= row.outcome != "framed";
        }
        if incomplete != saved.incomplete {
            return Err(InputError::InconsistentCoverage);
        }
        let (capture, rows) = Capture::split(backend, saved)?;
        Ok(Self::Backend(capture, rows))
    }
}
