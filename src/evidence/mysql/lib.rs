//! Offline MySQL Classic evidence. A reply-only socket never acquires a
//! statement identity, request boundary or status flags from a different source.
mod backend;
mod exchange;
mod links;
mod policy;

pub use backend::BackendEvent;
pub use exchange::{Awaiting, Command, Exchange, Format, Part, Preparation, Request, Terminator};
use gewyvern_evidence::framed::{self, Connection, Layout, Source};
pub use gewyvern_evidence::framed::{InputError, MAX_REPORT_BYTES};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
pub use links::{BackendCounts, Counts, ErrorLink, Links, Phase, Position, Status};
pub use policy::{ExchangeSummary, Outcome};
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
    match source {
        Source::Backend(capture, rows) => {
            let mut backend = BackendCounts::default();
            let mut report = Report::captured(
                KIND,
                capture,
                rows,
                |i, row, totals| {
                    totals.events += row.events.len();
                    let links = backend::scan(&row.events, totals, &mut backend)
                        .map_err(|j| InputError::InvalidEvent(i, j))?;
                    Ok(Observation {
                        outcome: row.outcome,
                        server_payload_segments: Some(row.server_payload_segments),
                        events: Some(row.events),
                        links,
                        exchange: None,
                    })
                },
                |t, _| t.events,
            )?;
            report.totals.backend = Some(backend);
            Ok(report)
        }
        Source::Trace(rows) => Report::trace(
            KIND,
            EXCHANGE,
            rows,
            |i, row, totals, summary| {
                let (links, exchange) = row
                    .scan(totals, summary)
                    .map_err(|j| InputError::InvalidEvent(i, j))?;
                Ok(Observation {
                    outcome: "trace".into(),
                    server_payload_segments: None,
                    events: None,
                    links,
                    exchange: Some(exchange),
                })
            },
            |t, _| t.events,
        ),
    }
}

/// Count one terminal reply per command. MORE_RESULTS, statement lifetime
/// and commands with no expected response are independent facts.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    diagnose(text)?.compare_ordered(client_completed, |_, rows| {
        rows.iter()
            .filter_map(|row| row.exchange.as_ref())
            .flat_map(|exchange| &exchange.commands)
            .filter(|cmd| matches!(cmd.outcome, Outcome::Completed | Outcome::Error))
            .count()
    })
}

// Keep the saved and native SQLSTATE bucket order identical.
#[doc(hidden)]
pub const SQLSTATES: [&str; 3] = ["other", "28000", "42000"];

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
