//! Read-only PostgreSQL evidence. A legacy backend report cannot prove
//! frontend operations or Sync, even when a ReadyForQuery follows an error.
mod exchange;
mod model;

use super::framed::{self, Connection, Layout, Source};
pub use super::framed::{InputError, MAX_REPORT_BYTES};
use crate::export::observations::bounded;
pub use exchange::{Cycle, Disposition, ExchangeSummary, Mode, Operation, Status};
pub use model::{Counts, ErrorLink, Event, FailedInterval, Kind, Phase, Ready, State, StateLinks};
use serde::{Deserialize, Serialize};

const KIND: &str = "postgres_evidence";
const BACKEND: &str = "postgres_v3_backend_events";
const EXCHANGE: &str = "postgres_v3_exchange_trace";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TraceRow {
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    events: Vec<Event>,
}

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

impl Connection for Observation {
    fn outcome(&self) -> &str {
        &self.outcome
    }

    fn unresolved(&self) -> bool {
        // A failed transaction is not a gap. Only an unfinished response is.
        match &self.cycles {
            Some(groups) => groups.iter().any(|g| g.ready.is_none()),
            None => self.links.last_ready.is_some_and(|last| {
                self.events[last.event_index + 1..]
                    .iter()
                    .any(|e| matches!(e.kind, Kind::DataRow | Kind::ErrorResponse))
            }),
        }
    }
}

impl Report {
    fn add(
        &mut self,
        outcome: String,
        segments: Option<u32>,
        events: Vec<Event>,
    ) -> Result<(), InputError> {
        let index = self.observations.len();
        let invalid = |i| InputError::InvalidEvent(index, i);
        let links = StateLinks::scan(&events, self.exchange_summary.is_some(), &mut self.totals)
            .map_err(invalid)?;
        let cycles = self
            .exchange_summary
            .as_mut()
            .map(|summary| exchange::correlate(&events, summary))
            .transpose()
            .map_err(invalid)?;
        self.push(Observation {
            outcome,
            server_payload_segments: segments,
            events,
            links,
            cycles,
        });
        Ok(())
    }
}

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let mut report =
        match Source::<Event, TraceRow>::decode(text, BACKEND, EXCHANGE, Layout::Boundary)? {
            Source::Backend(saved) => {
                let (mut report, rows) = Report::backend(KIND, BACKEND, saved)?;
                for row in rows {
                    report.add(row.outcome, Some(row.server_payload_segments), row.events)?;
                }
                report
            }
            Source::Trace(rows) => {
                let mut report = Report::new(KIND, EXCHANGE, rows.len());
                report.exchange_summary = Some(ExchangeSummary::default());
                for row in rows {
                    report.add("trace".into(), None, row.events)?;
                }
                report
            }
        };
    report.finish(report.totals.events);
    Ok(report)
}
