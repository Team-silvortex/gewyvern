//! Read-only PostgreSQL evidence. A legacy backend report cannot prove
//! frontend operations or Sync, even when a ReadyForQuery follows an error.
mod exchange;
mod model;

pub use super::database::{InputError, MAX_REPORT_BYTES};
use super::database::{Source, Start, assess};
use super::{Assessment, TcpCounters, scope_id};
use crate::export::observations::bounded;
pub use exchange::{Cycle, Disposition, ExchangeSummary, Mode, Operation, Status};
pub use model::{Counts, ErrorLink, Event, FailedInterval, Kind, Phase, Ready, State, StateLinks};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const BACKEND: &str = "postgres_v3_backend_events";
const EXCHANGE: &str = "postgres_v3_exchange_trace";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TraceRow {
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    events: Vec<Event>,
}

#[derive(Debug, Serialize)]
pub struct Report {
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
    pub observations: Vec<Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange_summary: Option<ExchangeSummary>,
}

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

impl Report {
    fn new(source_kind: &'static str) -> Self {
        Self {
            schema_version: 1,
            kind: "postgres_evidence",
            source_kind,
            assessment: Assessment::NoObservations,
            scope_sha256: None,
            remote_tcp_port: None,
            counters: None,
            incomplete: None,
            connections: 0,
            by_outcome: BTreeMap::new(),
            gap_connection_indexes: Vec::new(),
            totals: Counts::default(),
            observations: Vec::new(),
            exchange_summary: None,
        }
    }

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
        // A failed transaction can be fully observed. Only an unfinished
        // response boundary, not state E by itself, is missing evidence.
        let pending = match &cycles {
            Some(groups) => groups.iter().any(|g| g.ready.is_none()),
            None => links.last_ready.is_some_and(|last| {
                events[last.event_index + 1..]
                    .iter()
                    .any(|e| matches!(e.kind, Kind::DataRow | Kind::ErrorResponse))
            }),
        };
        if pending || (segments.is_some() && outcome != "framed") {
            self.gap_connection_indexes.push(index);
        }
        *self.by_outcome.entry(outcome.clone()).or_default() += 1;
        self.observations.push(Observation {
            outcome,
            server_payload_segments: segments,
            events,
            links,
            cycles,
        });
        self.connections += 1;
        Ok(())
    }
}

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let mut report =
        match Source::<Event, TraceRow>::decode(text, BACKEND, EXCHANGE, Start::Boundary)? {
            Source::Backend(saved) => {
                let mut report = Report::new(BACKEND);
                report.scope_sha256 =
                    Some(scope_id(&saved.cgroup).ok_or(InputError::InvalidReport)?);
                report.remote_tcp_port = Some(saved.remote_tcp_port);
                report.counters = Some(saved.counters);
                report.incomplete = Some(saved.incomplete);
                for row in saved.connections {
                    report.add(row.outcome, Some(row.server_payload_segments), row.events)?;
                }
                report
            }
            Source::Trace(rows) => {
                let mut report = Report::new(EXCHANGE);
                report.exchange_summary = Some(ExchangeSummary::default());
                for row in rows {
                    report.add("trace".into(), None, row.events)?;
                }
                report
            }
        };
    report.assessment = assess(
        report.incomplete,
        &report.gap_connection_indexes,
        report.totals.events,
    );
    Ok(report)
}
