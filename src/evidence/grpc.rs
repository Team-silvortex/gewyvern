//! gRPC evidence is an explicit annotation of a jointly ordered HTTP/2 trace.
//! A saved transport report alone cannot identify an RPC or its status.
mod exchange;
mod input;
mod messages;

pub use super::framed::{InputError, MAX_REPORT_BYTES};
use super::{Assessment, framed, http2};
pub use exchange::{ExchangeSummary, Outcome, Request, Reset, StatusSource, Unlinked, status_name};
pub use messages::{Message, MessageHeader, MessageTotals, Messages, Partial};
use serde::Serialize;

const TRACE: &str = "grpc_exchange_trace";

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
    let kind = framed::source_kind(text)?;
    let (transport, markers) = if kind == TRACE {
        let (report, annotations) = input::project(framed::trace_rows(text, TRACE)?)?;
        (report, Some(annotations))
    } else {
        (http2::read_source(text, &kind)?, None)
    };
    let mut gaps = transport.gap_connection_indexes.clone();
    let mut scope = Scope::TransportOnly;
    let mut source_kind = transport.source_kind;
    let mut exchange_summary = None;
    let mut observed = false;
    if let Some(markers) = markers {
        scope = Scope::GrpcExchange;
        source_kind = TRACE;
        let summary = exchange::read(&transport, markers, &mut gaps)?;
        gaps.sort_unstable();
        gaps.dedup();
        observed = !summary.requests.is_empty();
        exchange_summary = Some(summary);
    }
    let assessment = Assessment::from_coverage(
        observed,
        !gaps.is_empty() || transport.assessment == Assessment::Gaps,
    );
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
