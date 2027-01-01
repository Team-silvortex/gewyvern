//! Read-only PostgreSQL evidence. A legacy backend report cannot prove
//! frontend operations or Sync, even when a ReadyForQuery follows an error.
mod exchange;
mod model;
mod policy;

pub use exchange::{Cycle, Mode, Operation};
use gewyvern_evidence::framed::{self, Connection, Layout, Source};
pub use gewyvern_evidence::framed::{InputError, MAX_REPORT_BYTES};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
pub use model::{Counts, ErrorLink, Event, FailedInterval, Kind, Phase, Ready, State, StateLinks};
pub use policy::{Disposition, ExchangeSummary, Status};
use serde::Serialize;

const KIND: &str = "postgres_evidence";
const BACKEND: &str = "postgres_v3_backend_events";
const EXCHANGE: &str = "postgres_v3_exchange_trace";

type TraceRow = framed::Events<Event>;

pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_payload_segments: Option<u32>,
    pub events: Vec<Event>,
    #[serde(flatten)]
    pub links: StateLinks,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycles: Option<Vec<Cycle>>,
}

impl Observation {
    /// A backend-only trace may end with complete frames but no following
    /// Ready. This is not enough to reconstruct a frontend request.
    pub fn unclosed_backend_event(&self) -> Option<(usize, Kind)> {
        if self.cycles.is_some() {
            return None;
        }
        let last = self.links.last_ready?;
        self.events
            .iter()
            .enumerate()
            .skip(last.event_index.saturating_add(1))
            .find(|(_, e)| matches!(e.kind, Kind::DataRow | Kind::ErrorResponse))
            .map(|(i, e)| (i, e.kind))
    }
}

impl Connection for Observation {
    fn outcome(&self) -> &str {
        &self.outcome
    }

    fn unresolved(&self) -> bool {
        // A failed transaction is not a gap. Only an unfinished response is.
        match &self.cycles {
            Some(groups) => groups.iter().any(|g| g.ready.is_none()),
            None => self.unclosed_backend_event().is_some(),
        }
    }
}

fn observe(
    index: usize,
    outcome: String,
    server_payload_segments: Option<u32>,
    events: Vec<Event>,
    totals: &mut Counts,
    summary: Option<&mut ExchangeSummary>,
) -> Result<Observation, InputError> {
    let invalid = |i| InputError::InvalidEvent(index, i);
    let links = StateLinks::scan(&events, summary.is_some(), totals).map_err(invalid)?;
    let cycles = summary
        .map(|s| exchange::correlate(&events, s))
        .transpose()
        .map_err(invalid)?;
    Ok(Observation {
        outcome,
        server_payload_segments,
        events,
        links,
        cycles,
    })
}

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    match Source::<Event, TraceRow>::decode(text, BACKEND, EXCHANGE, Layout::Boundary)? {
        Source::Backend(capture, rows) => Report::captured(
            KIND,
            capture,
            rows,
            |i, row, t| {
                observe(
                    i,
                    row.outcome,
                    Some(row.server_payload_segments),
                    row.events,
                    t,
                    None,
                )
            },
            |t, _| t.events,
        ),
        Source::Trace(rows) => Report::trace(
            KIND,
            EXCHANGE,
            rows,
            |i, row, t, summary| observe(i, "trace".into(), None, row.events, t, Some(summary)),
            |t, _| t.events,
        ),
    }
}

/// One ReadyForQuery per closed cycle, including error recovery. The
/// initial Ready on each socket anchors the trace and has no cycle.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    diagnose(text)?.compare_ordered(client_completed, |s, _| s.cycles - s.open_cycles)
}

// Keep the saved and native SQLSTATE bucket order identical.
#[doc(hidden)]
pub const SQLSTATES: [&str; 10] = [
    "other", "28P01", "22012", "25P02", "23502", "23503", "23505", "23514", "55P03", "57014",
];

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
