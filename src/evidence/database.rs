//! Saved database observations have two distinct sources. Never supplement
//! missing request tags or status flags with a saved summary.
use super::tcp::{INGRESS, Input, Sockets};
use super::{Assessment, TcpCounters};
use crate::export::observations::{Object, bounded};
use serde::{Deserialize, de::DeserializeOwned};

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

#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "E: Deserialize<'de>"))]
pub(super) struct BackendRow<E> {
    socket_cookie: String,
    local_port: u16,
    pub outcome: String,
    pub server_payload_segments: u32,
    #[serde(deserialize_with = "bounded::<_, _, 32>")]
    pub events: Vec<E>,
}

// On a newly anchored socket the PostgreSQL observer is at a frame
// boundary, while the MySQL observer still awaits the greeting.
#[derive(Clone, Copy)]
pub(super) enum Start {
    Boundary,
    Greeting,
}

impl<E> BackendRow<E> {
    fn consistent(&self, start: Start) -> bool {
        let empty = self.events.is_empty();
        let payload = self.server_payload_segments != 0;
        match self.outcome.as_str() {
            "framed" if matches!(start, Start::Greeting) => !empty && payload,
            "framed" => empty || payload,
            "partial_frame" if matches!(start, Start::Greeting) => empty,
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

pub(super) enum Source<E, Row> {
    Backend(Input<BackendRow<E>>),
    Trace(Vec<Row>),
}

impl<E: DeserializeOwned, Row: DeserializeOwned> Source<E, Row> {
    pub(super) fn decode(
        text: &str,
        backend: &str,
        exchange: &str,
        start: Start,
    ) -> Result<Self, InputError> {
        if text.len() as u64 > MAX_REPORT_BYTES {
            return Err(InputError::TooLarge);
        }
        let Object(header) =
            serde_json::from_str::<Object<Header>>(text).map_err(|_| InputError::InvalidReport)?;
        if header.kind == exchange {
            let Object(trace) = serde_json::from_str::<Object<Exchange<Row>>>(text)
                .map_err(|_| InputError::InvalidReport)?;
            if trace.schema_version != 1 || trace.kind != exchange {
                return Err(InputError::InvalidReport);
            }
            return Ok(Self::Trace(trace.connections));
        }
        if header.kind != backend {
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
                || !row.consistent(start)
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

pub(super) fn assess(incomplete: Option<bool>, gaps: &[usize], events: usize) -> Assessment {
    if incomplete == Some(true) || !gaps.is_empty() {
        Assessment::Gaps
    } else if events == 0 {
        Assessment::NoObservations
    } else {
        Assessment::Observed
    }
}
