//! Saved OTLP export evidence. The validated HTTP or gRPC reader owns
//! correlation. Only independently observed response markers assert acceptance.
mod transport;

use super::{Assessment, framed, http};
use gewyvern_evidence::observations::Object;
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
use gewyvern_evidence_otlp as host;
pub use host::{Delivery, Issue, Link};
pub use host::{ExchangeSummary, Export, Marker, Outcome, Response, SignalTotals, Unlinked};
pub use host::{Items, Position, Signal};
use serde::Serialize;
pub use transport::Transport;

pub const MAX_REPORT_BYTES: u64 = http::MAX_REPORT_BYTES;
const TRACE: &str = "otlp_exchange_trace";

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    TooLarge,
    InvalidReport,
    ExportTraceRequired,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_check: Option<CompletionCheck>,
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
        let Object(trace) = serde_json::from_str::<Object<host::Trace<'_>>>(text)
            .map_err(|_| InputError::InvalidReport)?;
        if trace.kind != TRACE || trace.schema_version != 1 {
            return Err(InputError::InvalidReport);
        }
        let raw = trace.source.get();
        let transport = Transport::read(raw, &kind(raw)?)?;
        if !transport.accepts_markers() {
            return Err(InputError::InvalidReport);
        }
        (transport, Some(trace))
    } else {
        (Transport::read(text, &source_kind)?, None)
    };
    let (connections, inherited, coverage) = transport.coverage();
    let mut gaps = inherited.to_vec();
    let (scope, exchange_summary) = match markers {
        Some(trace) => {
            let summary =
                host::read(&transport.links(), trace, &mut gaps).map_err(|error| match error {
                    host::InputError::InvalidRequest(i) => InputError::InvalidRequest(i),
                    host::InputError::InvalidResponse(i) => InputError::InvalidResponse(i),
                })?;
            (Scope::OtlpExchange, Some(summary))
        }
        None => (Scope::TransportOnly, None),
    };
    let observed = exchange_summary
        .as_ref()
        .is_some_and(|s| !s.requests.is_empty());
    let assessment = coverage.with_annotations(observed, &mut gaps);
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
        completion_check: None,
    })
}

impl Report {
    fn exports(&self) -> Result<&ExchangeSummary, InputError> {
        self.exchange_summary
            .as_ref()
            .ok_or(InputError::ExportTraceRequired)
    }
}

/// Count explicit export outcomes, including failed calls. A successful
/// transport without an associated Export receipt is still unresolved.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    let mut report = diagnose(text)?;
    let s = report.exports()?;
    let observed =
        s.full_success + s.partial_rejection + s.all_rejected + s.rejections_observed + s.failure;
    report.completion_check = Some(CompletionCheck::compare(
        client_completed,
        observed as u64,
        &mut report.assessment,
    ));
    Ok(report)
}

gewyvern_evidence::count_report!(Report => ExportRejectionReport {
    export_rejection_check: ExportRejectionCheck { client_rejected_exports, observed_rejected_exports }
});

/// Count receipts reporting a positive rejection, not spans, log records or
/// data points. A missing sent total does not erase a witnessed rejection.
pub fn compare_rejected_exports(
    report: Report,
    client_rejected_exports: u64,
) -> Result<ExportRejectionReport, InputError> {
    let observed = report.exports()?.transport_success_with_rejections.len();
    Ok(ExportRejectionReport::compare(
        report,
        client_rejected_exports,
        observed,
    ))
}
