//! Offline MySQL Classic evidence. A reply-only socket never acquires a
//! statement identity, request boundary or status flags from a different source.
mod backend;
mod exchange;
mod links;

pub use super::database::{InputError, MAX_REPORT_BYTES};
use super::database::{Source, Start, assess};
use super::{Assessment, TcpCounters, scope_id};
pub use backend::BackendEvent;
pub use exchange::{
    Awaiting, Command, Exchange, ExchangeSummary, Format, Outcome, Part, Preparation, Request,
    Terminator,
};
pub use links::{BackendCounts, Counts, ErrorLink, Links, Phase, Position, Status};
use serde::Serialize;
use std::collections::BTreeMap;

const BACKEND: &str = "mysql_classic_single_column";
const EXCHANGE: &str = "mysql_classic_exchange_trace";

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<BackendEvent>>,
    #[serde(flatten)]
    pub links: Links,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange: Option<Exchange>,
}

impl Report {
    fn new(source_kind: &'static str) -> Self {
        Self {
            schema_version: 1,
            kind: "mysql_evidence",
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

    fn add(&mut self, row: Observation) {
        let gap = match &row.exchange {
            None => row.outcome != "framed",
            Some(trace) => {
                !trace.unmatched_statement_indexes.is_empty()
                    || trace
                        .commands
                        .last()
                        .is_some_and(|c| c.outcome == Outcome::Pending)
            }
        };
        if gap {
            self.gap_connection_indexes.push(self.connections);
        }
        *self.by_outcome.entry(row.outcome.clone()).or_default() += 1;
        self.observations.push(row);
        self.connections += 1;
    }
}

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let source =
        Source::<BackendEvent, exchange::Trace>::decode(text, BACKEND, EXCHANGE, Start::Greeting)?;
    let mut report = match source {
        Source::Backend(saved) => {
            let mut report = Report::new(BACKEND);
            report.scope_sha256 = Some(scope_id(&saved.cgroup).ok_or(InputError::InvalidReport)?);
            report.remote_tcp_port = Some(saved.remote_tcp_port);
            report.counters = Some(saved.counters);
            report.incomplete = Some(saved.incomplete);
            let mut backend = BackendCounts::default();
            for (i, row) in saved.connections.into_iter().enumerate() {
                report.totals.events += row.events.len();
                let links = backend::scan(&row.events, &mut report.totals, &mut backend)
                    .map_err(|j| InputError::InvalidEvent(i, j))?;
                report.add(Observation {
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
            let mut report = Report::new(EXCHANGE);
            let mut summary = ExchangeSummary::default();
            for (i, row) in rows.into_iter().enumerate() {
                let (links, exchange) = row
                    .scan(&mut report.totals, &mut summary)
                    .map_err(|j| InputError::InvalidEvent(i, j))?;
                report.add(Observation {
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
    report.assessment = assess(
        report.incomplete,
        &report.gap_connection_indexes,
        report.totals.events,
    );
    Ok(report)
}
