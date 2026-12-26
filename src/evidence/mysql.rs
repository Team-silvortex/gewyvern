//! Offline MySQL Classic evidence. A reply-only socket never acquires a
//! statement identity, request boundary or status flags from a different source.
mod backend;
mod exchange;
mod links;

use super::framed::{self, Connection, Layout, Source};
pub use super::framed::{InputError, MAX_REPORT_BYTES};
pub use backend::BackendEvent;
pub use exchange::{
    Awaiting, Command, Exchange, ExchangeSummary, Format, Outcome, Part, Preparation, Request,
    Terminator,
};
pub use links::{BackendCounts, Counts, ErrorLink, Links, Phase, Position, Status};
use serde::Serialize;

const KIND: &str = "mysql_evidence";
const BACKEND: &str = "mysql_classic_single_column";
const EXCHANGE: &str = "mysql_classic_exchange_trace";

pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_payload_segments: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<BackendEvent>>,
    #[serde(flatten)]
    pub links: Links,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange: Option<Exchange>,
}

impl Connection for Observation {
    fn outcome(&self) -> &str {
        &self.outcome
    }

    fn unresolved(&self) -> bool {
        self.exchange.as_ref().is_some_and(|trace| {
            !trace.unmatched_statement_indexes.is_empty()
                || trace
                    .commands
                    .last()
                    .is_some_and(|c| c.outcome == Outcome::Pending)
        })
    }
}

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let source =
        Source::<BackendEvent, exchange::Trace>::decode(text, BACKEND, EXCHANGE, Layout::Greeting)?;
    let mut report = match source {
        Source::Backend(saved) => {
            let (mut report, rows) = Report::backend(KIND, BACKEND, saved)?;
            let mut backend = BackendCounts::default();
            for (i, row) in rows.into_iter().enumerate() {
                report.totals.events += row.events.len();
                let links = backend::scan(&row.events, &mut report.totals, &mut backend)
                    .map_err(|j| InputError::InvalidEvent(i, j))?;
                report.push(Observation {
                    outcome: row.outcome,
                    server_payload_segments: Some(row.server_payload_segments),
                    events: Some(row.events),
                    links,
                    exchange: None,
                });
            }
            report.totals.backend = Some(backend);
            report
        }
        Source::Trace(rows) => {
            let mut report = Report::new(KIND, EXCHANGE, rows.len());
            let mut summary = ExchangeSummary::default();
            for (i, row) in rows.into_iter().enumerate() {
                let (links, exchange) = row
                    .scan(&mut report.totals, &mut summary)
                    .map_err(|j| InputError::InvalidEvent(i, j))?;
                report.push(Observation {
                    outcome: "trace".into(),
                    server_payload_segments: None,
                    events: None,
                    links,
                    exchange: Some(exchange),
                });
            }
            report.exchange_summary = Some(summary);
            report
        }
    };
    report.finish(report.totals.events);
    Ok(report)
}
