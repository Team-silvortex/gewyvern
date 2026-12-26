//! HTTP/2 observations are scoped to one socket. Capture directions have no
//! common clock; only a separate, ordered trace can identify request starts.
mod capture;
mod credit;
mod exchange;
mod frame;
mod push;
mod summary;

use super::framed::{self, Connection};
pub use super::framed::{InputError, MAX_REPORT_BYTES};
pub use capture::{Direction, PaddedFrames, SequenceContext};
pub use credit::{AdjustedStreams, Credit};
pub use exchange::{Event, ExchangeSummary, Issue, Request, State};
pub(super) use exchange::{Ordered, Trace};
pub use frame::{Frame, Side};
pub use push::{Promise, PushSettings, Setting};
use serde::Serialize;
pub use summary::{Activity, Counts, Data, Grant, Reset, Stream, StreamSide, Updates};

const KIND: &str = "http2_evidence";
const SERVER: &str = "http2_server_frames";
const DIRECTIONS: &str = "http2_stream_directions";
const PUSH: &str = "http2_push_settings";
const FLOW: &str = "http2_stream_flow";
const TRACE: &str = "http2_exchange_trace";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Server,
    Directions,
    Push,
    Flow,
    Trace,
}

impl Mode {
    fn detailed(self) -> bool {
        matches!(self, Self::Flow | Self::Trace)
    }
}

pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<Direction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<Direction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push_settings: Option<PushSettings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<Event>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_open_requests: Option<usize>,
    pub streams: Vec<Stream>,
    pub interleaved_data: bool,
    #[serde(skip)]
    gap: bool,
}

impl Connection for Observation {
    fn outcome(&self) -> &str {
        &self.outcome
    }

    fn unresolved(&self) -> bool {
        self.gap
    }
}

/// Read a saved capture or independently ordered trace, without opening a
/// socket. Only the latter can populate `exchange_summary`.
pub fn diagnose(text: &str) -> Result<Report, InputError> {
    read_source(text, &framed::source_kind(text)?)
}

pub(super) fn read_source(text: &str, kind: &str) -> Result<Report, InputError> {
    let mut report = match kind {
        SERVER => capture::read(text, SERVER, Mode::Server)?,
        DIRECTIONS => capture::read(text, DIRECTIONS, Mode::Directions)?,
        PUSH => capture::read(text, PUSH, Mode::Push)?,
        FLOW => capture::read(text, FLOW, Mode::Flow)?,
        TRACE => return read_ordered(framed::trace_rows(text, TRACE)?),
        _ => return Err(InputError::InvalidReport),
    };
    report.finish(report.totals.observed_connections);
    Ok(report)
}

/// Reuse the same stream lifecycle for typed projections of other protocols.
pub(super) fn read_ordered(rows: Vec<Trace>) -> Result<Report, InputError> {
    let mut report = exchange::read(rows)?;
    report.finish(report.totals.observed_connections);
    Ok(report)
}
