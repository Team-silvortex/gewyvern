//! Saved OTLP export evidence. The validated HTTP or gRPC reader owns
//! correlation. Only independently observed response markers assert acceptance.
mod exchange;
mod input;
mod transport;

use super::{Assessment, framed, http};
use crate::export::observations::Object;
pub use exchange::{ExchangeSummary, Export, Marker, Outcome, Response, SignalTotals, Unlinked};
pub use input::{Items, Position, Signal};
use serde::Serialize;
pub use transport::{Delivery, Issue, Link, Transport};

pub const MAX_REPORT_BYTES: u64 = http::MAX_REPORT_BYTES;
const TRACE: &str = "otlp_exchange_trace";

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    TooLarge,
    InvalidReport,
    Http(http::InputError),
    Framed(framed::InputError),
    InvalidRequest(usize),
    InvalidResponse(usize),
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    TransportOnly,
    OtlpExchange,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u8,
    pub kind: &'static str,
    pub source_kind: String,
    pub scope: Scope,
    pub assessment: Assessment,
    pub connections: usize,
    pub gap_connection_indexes: Vec<usize>,
    pub transport: Transport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange_summary: Option<ExchangeSummary>,
}

fn kind(text: &str) -> Result<String, InputError> {
    framed::source_kind_with_limit(text, MAX_REPORT_BYTES).map_err(|e| match e {
        framed::InputError::TooLarge => InputError::TooLarge,
        _ => InputError::InvalidReport,
    })
}

/// Diagnose a single saved file. An unannotated source can supply transport
/// evidence, but never identifies an export or the number of accepted items.
pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let source_kind = kind(text)?;
    let (transport, markers) = if source_kind == TRACE {
        let Object(trace) = serde_json::from_str::<Object<input::Trace<'_>>>(text)
            .map_err(|_| InputError::InvalidReport)?;
        if trace.kind != TRACE || trace.schema_version != 1 {
            return Err(InputError::InvalidReport);
        }
        let raw = trace.source.get();
        let transport = Transport::read(raw, &kind(raw)?)?;
        if !transport.accepts_markers() {
            return Err(InputError::InvalidReport);
        }
        (transport, Some((trace.requests, trace.responses)))
    } else {
        (Transport::read(text, &source_kind)?, None)
    };
    let (connections, inherited, coverage) = transport.coverage();
    let mut gaps = inherited.to_vec();
    let (scope, exchange_summary) = match markers {
        Some((requests, responses)) => {
            let summary = exchange::read(&transport, requests, responses, &mut gaps)?;
            gaps.sort_unstable();
            gaps.dedup();
            (Scope::OtlpExchange, Some(summary))
        }
        None => (Scope::TransportOnly, None),
    };
    let assessment = Assessment::from_coverage(
        exchange_summary
            .as_ref()
            .is_some_and(|s| !s.requests.is_empty()),
        !gaps.is_empty() || *coverage == Assessment::Gaps,
    );
    Ok(Report {
        schema_version: 1,
        kind: "otlp_evidence",
        source_kind,
        scope,
        assessment,
        connections,
        gap_connection_indexes: gaps,
        transport,
        exchange_summary,
    })
}
