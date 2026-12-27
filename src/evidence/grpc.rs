//! gRPC evidence is an explicit annotation of a jointly ordered HTTP/2 trace.
//! A saved transport report alone cannot identify an RPC or its status.
mod exchange;
mod input;

pub use super::framed::{InputError, MAX_REPORT_BYTES};
use super::{Assessment, framed, http2};
pub use gewyvern_evidence_grpc::{
    ExchangeSummary, Outcome, Request, Reset, StatusSource, Unlinked, status_name,
};
pub use gewyvern_evidence_grpc::{Message, MessageHeader, MessageTotals, Messages, Partial};
use serde::Serialize;

pub(super) const TRACE: &str = "grpc_exchange_trace";

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    TransportOnly,
    GrpcExchange,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u8,
    pub kind: &'static str,
    pub source_kind: &'static str,
    pub scope: Scope,
    pub assessment: Assessment,
    pub connections: usize,
    pub gap_connection_indexes: Vec<usize>,
    pub transport: http2::Report,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange_summary: Option<ExchangeSummary>,
}

/// Read a saved HTTP/2 report or an independently annotated gRPC trace.
/// No status, method or message is derived from unannotated transport data.
pub fn diagnose(text: &str) -> Result<Report, InputError> {
    read_source(text, &framed::source_kind(text)?)
}

pub(super) fn read_source(text: &str, kind: &str) -> Result<Report, InputError> {
    let (transport, markers) = if kind == TRACE {
        let (report, annotations) = input::project(framed::trace_rows(text, TRACE)?)?;
        (report, Some(annotations))
    } else {
        (http2::read_source(text, kind)?, None)
    };
    let mut gaps = transport.gap_connection_indexes.clone();
    let (scope, source_kind, exchange_summary) = if let Some(markers) = markers {
        let summary = exchange::read(&transport, markers, &mut gaps)?;
        (Scope::GrpcExchange, TRACE, Some(summary))
    } else {
        (Scope::TransportOnly, transport.source_kind, None)
    };
    let observed = exchange_summary
        .as_ref()
        .is_some_and(|s| !s.requests.is_empty());
    let assessment = transport.assessment.with_annotations(observed, &mut gaps);
    Ok(Report {
        schema_version: 1,
        kind: "grpc_evidence",
        source_kind,
        scope,
        assessment,
        connections: transport.connections,
        gap_connection_indexes: gaps,
        transport,
        exchange_summary,
    })
}
