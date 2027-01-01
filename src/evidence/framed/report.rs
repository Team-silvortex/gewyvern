//! Assemble saved capture or independent trace rows. No parsing or CLI policy.
use super::{Capture, InputError};
use crate::{Assessment, CompletionCheck, TcpCounters};
use serde::Serialize;
use std::collections::BTreeMap;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_check: Option<CompletionCheck>,
}

pub trait Connection {
    fn outcome(&self) -> &str;
    fn unresolved(&self) -> bool {
        self.outcome() == "gaps"
    }
}

#[derive(Debug, Serialize)]
pub struct EventLog<E> {
    pub outcome: &'static str,
    pub events: Vec<E>,
}

impl<E> Connection for EventLog<E> {
    fn outcome(&self) -> &str {
        self.outcome
    }
}

impl<C: Default, R: Connection, S> Report<C, R, S> {
    pub fn ordered_summary(&self) -> Result<&S, InputError> {
        self.exchange_summary
            .as_ref()
            .ok_or(InputError::OrderedTraceRequired)
    }

    /// For units that need request links, a directional capture is not a
    /// trace with zero replies. Let the reader choose the unit.
    pub fn compare_ordered(
        mut self,
        client_completed: u64,
        completed: impl FnOnce(&S, &[R]) -> usize,
    ) -> Result<Self, InputError> {
        let observed = completed(self.ordered_summary()?, &self.observations);
        CompletionCheck::replace(
            &mut self.completion_check,
            client_completed,
            observed as u64,
            &mut self.assessment,
        );
        Ok(self)
    }

    fn new(kind: &'static str, source_kind: &'static str, capacity: usize) -> Self {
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
            completion_check: None,
        }
    }

    fn finish(mut self, observed: usize) -> Result<Self, InputError> {
        // Coverage is a fact about the saved maps, not about a protocol's
        // pending transactions. Either can cause gaps in the final assessment.
        let mut incomplete = self
            .counters
            .as_ref()
            .is_some_and(|c| c != &TcpCounters::default());
        self.connections = self.observations.len();
        for (i, row) in self.observations.iter().enumerate() {
            let outcome = row.outcome();
            let missing = self.incomplete.is_some() && outcome != "framed";
            incomplete |= missing;
            if missing || row.unresolved() {
                self.gap_connection_indexes.push(i);
            }
            *self.by_outcome.entry(outcome.to_owned()).or_default() += 1;
        }
        if self.incomplete.is_some_and(|value| value != incomplete) {
            return Err(InputError::InconsistentCoverage);
        }
        let gaps = incomplete || !self.gap_connection_indexes.is_empty();
        self.assessment = Assessment::from_coverage(observed != 0, gaps);
        Ok(self)
    }

    /// A saved socket row cannot acquire a trace summary through this path.
    pub fn captured<T>(
        kind: &'static str,
        capture: Capture,
        rows: Vec<T>,
        mut read: impl FnMut(usize, T, &mut C) -> Result<R, InputError>,
        observed: impl FnOnce(&C, &[R]) -> usize,
    ) -> Result<Self, InputError> {
        let mut report = Self::new(kind, capture.source, rows.len());
        report.scope_sha256 = Some(capture.scope_sha256);
        report.remote_tcp_port = Some(capture.port);
        report.counters = Some(capture.counters);
        report.incomplete = Some(capture.incomplete);
        for (i, row) in rows.into_iter().enumerate() {
            report.observations.push(read(i, row, &mut report.totals)?);
        }
        let count = observed(&report.totals, &report.observations);
        report.finish(count)
    }

    /// Only the protocol can decide when a session or a cross-socket
    /// timeline has settled. Reuse its vector rather than copying every row.
    pub fn correlated(
        kind: &'static str,
        source: &'static str,
        scan: impl FnOnce(&mut C) -> Result<(Vec<R>, S), InputError>,
        finish: impl FnOnce(&C, &mut S) -> usize,
    ) -> Result<Self, InputError> {
        let mut report = Self::new(kind, source, 0);
        let (rows, mut summary) = scan(&mut report.totals)?;
        report.observations = rows;
        let count = finish(&report.totals, &mut summary);
        report.exchange_summary = Some(summary);
        report.finish(count)
    }

    pub fn trace<T>(
        kind: &'static str,
        source: &'static str,
        rows: Vec<T>,
        mut read: impl FnMut(usize, T, &mut C, &mut S) -> Result<R, InputError>,
        finish: impl FnOnce(&C, &mut S) -> usize,
    ) -> Result<Self, InputError>
    where
        S: Default,
    {
        Self::correlated(
            kind,
            source,
            |totals| {
                let mut observations = Vec::with_capacity(rows.len());
                let mut summary = S::default();
                for (i, row) in rows.into_iter().enumerate() {
                    observations.push(read(i, row, totals, &mut summary)?);
                }
                Ok((observations, summary))
            },
            finish,
        )
    }
}
