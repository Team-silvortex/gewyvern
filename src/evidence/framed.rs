//! Saved framed observations have two distinct sources. Never supplement
//! missing request tags or status flags with a saved summary.
use super::tcp::{INGRESS, Input, Sockets, present};
use super::{Assessment, TcpCounters, scope_id};
use crate::export::observations::{Object, bounded};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

pub const MAX_REPORT_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    TooLarge,
    InvalidReport,
    InvalidConnection(usize),
    InvalidEvent(usize, usize),
    InconsistentCoverage,
}

#[derive(Deserialize)]
struct Header {
    kind: String,
}

pub(super) fn source_kind(text: &str) -> Result<String, InputError> {
    source_kind_with_limit(text, MAX_REPORT_BYTES)
}

pub(super) fn source_kind_with_limit(text: &str, limit: u64) -> Result<String, InputError> {
    if text.len() as u64 > limit {
        return Err(InputError::TooLarge);
    }
    let Object(header) =
        serde_json::from_str::<Object<Header>>(text).map_err(|_| InputError::InvalidReport)?;
    Ok(header.kind)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "E: Deserialize<'de>"))]
pub(super) struct BackendRow<E> {
    socket_cookie: String,
    local_port: u16,
    pub outcome: String,
    pub server_payload_segments: u32,
    #[serde(default, deserialize_with = "present")]
    pub max_replies_per_segment: Option<u32>,
    #[serde(deserialize_with = "bounded::<_, _, 32>")]
    pub events: Vec<E>,
}

// Newly anchored MySQL and MQTT sockets await a greeting. Only the Memcached
// renderer also records the peak number of completed frames in a segment.
#[derive(Clone, Copy)]
pub(super) enum Layout {
    Boundary,
    Greeting,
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
            "framed" => empty || payload,
            "partial_frame" if matches!(layout, Layout::Greeting) => empty,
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
    #[serde(deserialize_with = "bounded::<_, _, 64>")]
    connections: Vec<Row>,
}

pub(super) fn trace_rows<Row: DeserializeOwned>(
    text: &str,
    expected: &str,
) -> Result<Vec<Row>, InputError> {
    let Object(trace) = serde_json::from_str::<Object<Exchange<Row>>>(text)
        .map_err(|_| InputError::InvalidReport)?;
    if trace.schema_version != 1 || trace.kind != expected {
        return Err(InputError::InvalidReport);
    }
    Ok(trace.connections)
}

pub(super) enum Source<E, Row> {
    Backend(Input<BackendRow<E>>),
    Trace(Vec<Row>),
}

impl<E: DeserializeOwned, Row: DeserializeOwned> Source<E, Row> {
    pub(super) fn decode(
        text: &str,
        backend: &str,
        exchange: &str,
        layout: Layout,
    ) -> Result<Self, InputError> {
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
        Ok(Self::Backend(saved))
    }
}

/// The shared v1 envelope. Each protocol owns its row, counters, and trace summary.
#[derive(Debug, Serialize)]
pub struct Report<Counts, Row, Summary> {
    pub schema_version: u8,
    pub kind: &'static str,
    pub source_kind: &'static str,
    pub assessment: Assessment,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_tcp_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counters: Option<TcpCounters>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incomplete: Option<bool>,
    pub connections: usize,
    pub by_outcome: BTreeMap<String, usize>,
    pub gap_connection_indexes: Vec<usize>,
    pub totals: Counts,
    pub observations: Vec<Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange_summary: Option<Summary>,
}

pub(super) trait Connection {
    fn outcome(&self) -> &str;
    fn unresolved(&self) -> bool;
}

impl<C: Default, R, S> Report<C, R, S> {
    pub(super) fn new(kind: &'static str, source_kind: &'static str, capacity: usize) -> Self {
        Self {
            schema_version: 1,
            kind,
            source_kind,
            assessment: Assessment::NoObservations,
            scope_sha256: None,
            remote_tcp_port: None,
            counters: None,
            incomplete: None,
            connections: 0,
            by_outcome: BTreeMap::new(),
            gap_connection_indexes: Vec::new(),
            totals: C::default(),
            observations: Vec::with_capacity(capacity),
            exchange_summary: None,
        }
    }

    pub(super) fn backend<E>(
        kind: &'static str,
        source_kind: &'static str,
        saved: Input<E>,
    ) -> Result<(Self, Vec<E>), InputError> {
        let mut report = Self::new(kind, source_kind, saved.connections.len());
        report.scope_sha256 = Some(scope_id(&saved.cgroup).ok_or(InputError::InvalidReport)?);
        report.remote_tcp_port = Some(saved.remote_tcp_port);
        report.counters = Some(saved.counters);
        report.incomplete = Some(saved.incomplete);
        Ok((report, saved.connections))
    }

    pub(super) fn push(&mut self, row: R)
    where
        R: Connection,
    {
        let outcome = row.outcome();
        if (self.incomplete.is_some() && outcome != "framed") || row.unresolved() {
            self.gap_connection_indexes.push(self.observations.len());
        }
        *self.by_outcome.entry(outcome.to_owned()).or_default() += 1;
        self.observations.push(row);
        self.connections = self.observations.len();
    }

    pub(super) fn finish(&mut self, observed: usize) {
        let gaps = self.incomplete == Some(true) || !self.gap_connection_indexes.is_empty();
        self.assessment = Assessment::from_coverage(observed != 0, gaps);
    }
}
