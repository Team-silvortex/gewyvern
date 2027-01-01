use gewyvern::evidence::Assessment;
use gewyvern::evidence::otlp::{
    Delivery, Export, ExportRejectionCheck, ExportRejectionReport, InputError, Issue, Items,
    MAX_REPORT_BYTES, Marker, Outcome, Position, Report, Transport,
};

pub(super) const HELP: &str = "gewyvern evidence otlp --report REPORT.json [--client-completed N] [--client-rejected-exports N] [--json | --review-json]
  Compare a saved otlp_exchange_trace v1 with HTTP/1.1 timing, ordered HTTP/2
  or gRPC events. Separate transport success, export success, rejected items
  and failed calls. HTTP 200 or grpc-status 0 alone is not an export receipt.
  Raw HTTP, HTTP/2 or gRPC reports supply transport evidence only.
  --client-completed N: linked Export receipts and explicit call failures.
  --client-rejected-exports N: receipts reporting any rejected items.
  Count attempts, not items. Use either or both with an OTLP trace only.
  No network, capture, telemetry payloads, retries or runtime state writes.
  Exit 0: observed, including errors; 3: gaps, count mismatch or no exports; 2: input error.";

pub(super) fn explain(err: InputError) -> String {
    match err {
        InputError::TooLarge => format!("OTLP report exceeds {MAX_REPORT_BYTES} bytes"),
        InputError::ExportTraceRequired => "--client-completed and --client-rejected-exports require an otlp_exchange_trace; a transport report alone cannot establish export outcomes".into(),
        InputError::InvalidReport => "expected otlp_exchange_trace v1 with HTTP timing, ordered HTTP/2 or gRPC evidence, or an unannotated transport report".into(),
        InputError::Http(e) => super::http::explain(e),
        InputError::Framed(e) => super::grpc::explain(e),
        InputError::InvalidRequest(i) => format!("check OTLP request position, uniqueness and count at requests[{i}]"),
        InputError::InvalidResponse(i) => format!("check OTLP response position, uniqueness and rejection count at responses[{i}]"),
    }
}

fn location(at: Position) -> String {
    let i = at.connection();
    match at {
        Position::Transaction {
            socket_transaction_index,
            ..
        } => format!("connections[{i}] socket transaction {socket_transaction_index}"),
        Position::Stream {
            stream_id,
            event_index,
            ..
        } => format!("connections[{i}].events[{event_index}] stream {stream_id}"),
    }
}

fn issue(reason: Issue) -> &'static str {
    match reason {
        Issue::NotRetained => "transaction not retained",
        Issue::NotPost => "not a POST",
        Issue::NoRequest => "no matching request",
        Issue::WrongStream => "stream ID mismatch",
        Issue::WrongEvent => "wrong event",
        Issue::AfterReset => "after reset",
        Issue::AfterEnd => "after END_STREAM",
        Issue::SignalMismatch => "signal mismatch",
        Issue::UnexpectedResponse => "response without transport success",
        Issue::MissingResponse => "no verified export response",
        Issue::IncompleteMessage => "incomplete message",
        Issue::NotUnary => "expected one request and one response message",
        Issue::IncompleteUpload => "upload not complete at response",
    }
}

fn priority(req: &Export) -> usize {
    match req.outcome {
        Outcome::AllRejected | Outcome::PartialRejection | Outcome::RejectionsObserved => 0,
        Outcome::Failure => 1,
        Outcome::Unknown => 2,
        Outcome::FullSuccess if req.response.as_ref().is_some_and(|r| r.warning_only) => 3,
        Outcome::FullSuccess => 4,
    }
}

fn example(index: usize, req: &Export) {
    let link = &req.link;
    let location = location(link.request_at);
    let http = link
        .http_status
        .map_or_else(|| "unknown".into(), |v| v.to_string());
    let grpc = link
        .grpc_status
        .map(|v| format!(", grpc-status {v}"))
        .unwrap_or_default();
    let status = match link.delivery {
        Delivery::Success => "transport success",
        Delivery::HttpError => "HTTP error",
        Delivery::GrpcError => "gRPC error",
        Delivery::UnexpectedStatus => "unexpected status",
        Delivery::MissingGrpcStatus => "missing grpc-status",
        Delivery::Reset => "reset before terminal response",
        Delivery::Pending => "pending",
        Delivery::Ambiguous => "ambiguous request",
    };
    let outcome = match req.outcome {
        Outcome::FullSuccess if req.response.as_ref().is_some_and(|r| r.warning_only) => {
            "full success with warning"
        }
        Outcome::FullSuccess => "full success",
        Outcome::PartialRejection => "partial rejection",
        Outcome::AllRejected => "all rejected",
        Outcome::RejectionsObserved => "rejections observed, total unknown",
        Outcome::Failure => "export failed",
        Outcome::Unknown => "export unknown",
    };
    let n = |v: Option<Items>| v.map_or_else(|| "?".into(), |v| v.0.to_string());
    println!("  request[{index}] {location}: HTTP {http}{grpc} ({status}); {outcome}");
    println!(
        "    {} sent/accepted/rejected: {}/{}/{}",
        req.signal.unit(),
        n(req.sent_items),
        n(req.accepted_items),
        n(req.rejected_items)
    );
    if let Some(reason) = req.issue {
        println!("    Gap: {}", issue(reason));
    }
}

pub(super) fn render(report: &Report) {
    render_report(report, None);
}

pub(super) fn observed_secondary(checked: &ExportRejectionReport) -> u64 {
    checked.export_rejection_check.observed_rejected_exports
}

pub(super) fn render_checked(checked: &ExportRejectionReport) {
    render_report(&checked.report, Some(&checked.export_rejection_check));
}

fn render_report(report: &Report, rejections: Option<&ExportRejectionCheck>) {
    let gaps = match (
        report
            .completion_check
            .as_ref()
            .is_some_and(|c| c.absolute_difference != 0),
        rejections.is_some_and(|c| c.absolute_difference != 0),
    ) {
        (true, true) => "gaps; both client counts differ",
        (true, false) => "gaps; export completion counts differ",
        (false, true) => "gaps; rejected-export counts differ",
        (false, false) => "gaps",
    };
    let label = super::verdict(&report.assessment, "no export observations", gaps);
    let transport = match &report.transport {
        Transport::Http(_) => "HTTP/1.1",
        Transport::Http2(_) => "HTTP/2",
        Transport::Grpc(_) => "gRPC",
    };
    println!(
        "OTLP evidence: {label} ({transport}, {} connections)",
        report.connections
    );
    match &report.transport {
        Transport::Http(r) if r.assessment == Assessment::Gaps => {
            println!("  HTTP/1.1 transport gaps:");
            super::http::render_coverage(r);
        }
        Transport::Http2(r) if r.assessment == Assessment::Gaps => {
            println!("  HTTP/2 transport gaps:");
            super::http2::render_transport(r);
        }
        Transport::Grpc(r) if r.assessment == Assessment::Gaps => {
            println!("  gRPC transport gaps:");
            super::grpc::render_coverage(r);
        }
        _ => {}
    }
    let Some(s) = &report.exchange_summary else {
        println!(
            "  Transport only: no OTLP markers. HTTP 200 or grpc-status 0 alone is not an export receipt."
        );
        println!("  Supply an independent otlp_exchange_trace to associate exports.");
        return;
    };
    let rpc = match &report.transport {
        Transport::Grpc(_) => format!(" linked grpc-status 0: {};", s.grpc_ok),
        _ => String::new(),
    };
    println!(
        "  {} exports: HTTP 200: {};{rpc} transport success: {}",
        s.requests.len(),
        s.http_200,
        s.transport_success
    );
    println!(
        "  Full success: {} (warning only: {}); partial rejection: {}; all rejected: {}",
        s.full_success, s.warning_only, s.partial_rejection, s.all_rejected
    );
    println!(
        "  Rejections with unknown total: {}; failed calls: {}; unknown: {}; unlinked markers: {}",
        s.rejections_observed,
        s.failure,
        s.unknown,
        s.unlinked.len()
    );
    if let Some(check) = &report.completion_check {
        super::comparison(check, "linked Export receipts plus explicit call failures");
    }
    if let Some(check) = rejections {
        let detail = super::preview::count_detail(&check.relation, check.absolute_difference);
        println!(
            "  Rejection comparison: {} client vs {} observed exports reporting rejected items (not items or failed calls); {detail}.",
            check.client_rejected_exports, check.observed_rejected_exports
        );
    }
    if s.unknown > 0 {
        println!("  Unresolved exports do not establish loss or timeout.");
    }
    if s.rejections_observed > 0 {
        println!(
            "  A rejection without a sent total cannot distinguish partial from total rejection."
        );
    }
    for (signal, t) in &s.by_signal {
        let known = |n: Items, missing| {
            if t.requests == missing {
                "?".into()
            } else {
                n.0.to_string()
            }
        };
        println!(
            "  Known {} sent/accepted/rejected: {}/{}/{}; missing counts: {}/{}/{}",
            signal.unit(),
            known(t.known_sent_items, t.unknown_sent_counts),
            known(t.known_accepted_items, t.unknown_accepted_counts),
            known(t.known_rejected_items, t.unknown_rejected_counts),
            t.unknown_sent_counts,
            t.unknown_accepted_counts,
            t.unknown_rejected_counts
        );
    }
    for u in super::preview::varied(&s.unlinked, [4], |u| (0, u.issue)) {
        let kind = match u.marker {
            Marker::Request => "requests",
            Marker::Response => "responses",
        };
        println!(
            "  Unlinked {kind}[{}] at {}: {}",
            u.index,
            location(u.at),
            issue(u.issue)
        );
    }
    for (i, r) in super::preview::varied(s.requests.iter().enumerate(), [3; 5], |(_, r)| {
        (priority(r), (r.outcome, r.issue, r.link.delivery))
    }) {
        example(i, r);
    }
    println!(
        "  ? means unknown, not zero. Acknowledgement is not downstream persistence. Use --json for all positions."
    );
}
