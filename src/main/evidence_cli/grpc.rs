use gewyvern::evidence::grpc::{
    InputError, MAX_REPORT_BYTES, MessageTotals, Outcome, Partial, Report, Request, StatusSource,
};
use gewyvern::evidence::http2::{self, Issue, Side};

pub(super) const HELP: &str =
    "gewyvern evidence grpc --report REPORT.json [--client-completed N] [--json | --review-json]
  Read a grpc_exchange_trace v1 with ordered HTTP/2 frames, gRPC request
  markers, message lengths and explicit terminal status. HTTP 200 alone
  is not RPC success. A reset is not a grpc-status.
  A capture-http2 report or http2_exchange_trace is transport evidence only.
  --client-completed N: grpc_exchange_trace only. Count linked terminal
  grpc-status values, including errors. A difference is not a loss count.
  No network, capture, startup, raw headers, payloads or runtime state writes.
  Exit 0: observed, including RPC errors; 3: gaps or no RPC observations; 2: input error.";

pub(super) fn explain(err: InputError) -> String {
    match err {
        InputError::TooLarge => format!("gRPC report exceeds {MAX_REPORT_BYTES} bytes"),
        InputError::InvalidReport => {
            "expected grpc_exchange_trace v1, http2_exchange_trace v1 or a capture-http2 v1 report"
                .into()
        }
        InputError::InvalidConnection(i) => {
            format!("inconsistent gRPC trace or HTTP/2 accounting at connections[{i}]")
        }
        InputError::InvalidEvent(i, j) => format!(
            "check HTTP/2 frame, gRPC markers and message lengths at connections[{i}], events[{j}] in its source list"
        ),
        InputError::InconsistentCoverage => {
            "inconsistent HTTP/2 coverage: check counters, directions and capacity".into()
        }
        InputError::OrderedTraceRequired => "--client-completed requires a grpc_exchange_trace; HTTP/2 alone cannot verify RPC results".into(),
    }
}

fn activity(name: &str, t: &MessageTotals) {
    println!(
        "  {name}: {} complete messages, {} body octets; {} compressed, {} empty, {} spanning DATA frames, {} partial",
        t.completed, t.message_octets, t.compressed, t.empty, t.spanning_frames, t.partial
    );
}

fn priority(request: &Request, stream: Option<&http2::Request>) -> usize {
    match request.outcome {
        Outcome::StatusError if request.http_status == Some(200) => 0,
        Outcome::MissingStatus | Outcome::Ambiguous | Outcome::Pending => 1,
        _ if request.client.partial.is_some() || request.server.partial.is_some() => 1,
        _ if stream.is_some_and(|s| s.pending_ends.is_some()) => 1,
        Outcome::StatusError | Outcome::ResetWithoutStatus => 2,
        _ if request.reset.is_some() => 2,
        Outcome::StatusOk => 3,
    }
}

fn sender(side: Side) -> &'static str {
    match side {
        Side::Client => "client",
        Side::Server => "server",
    }
}

fn request(n: usize, r: &Request, stream: Option<&http2::Request>) {
    let http = r
        .http_status
        .map_or_else(|| "unknown".into(), |code| code.to_string());
    let status = match (r.grpc_status, r.grpc_status_name, r.status_at) {
        (Some(code), Some(name), Some(j)) => {
            let source = if r.status_source == Some(StatusSource::TrailersOnly) {
                "trailers-only"
            } else {
                "trailers"
            };
            format!("grpc-status {code} {name} ({source} at events[{j}])")
        }
        _ => "no grpc-status".into(),
    };
    let state = match r.outcome {
        Outcome::StatusOk => "status OK",
        Outcome::StatusError => "status error",
        Outcome::MissingStatus => "missing terminal status",
        Outcome::ResetWithoutStatus => "reset without status",
        Outcome::Pending => "pending",
        Outcome::Ambiguous => "ambiguous",
    };
    println!(
        "  request[{n}] connections[{}].events[{}] stream {}: HTTP {http}, {status}; {state}; client/server messages {}/{}",
        r.connection_index,
        r.request_headers_at,
        r.stream_id,
        r.client.messages.len(),
        r.server.messages.len()
    );
    if let Some(reset) = &r.reset {
        let sender = sender(reset.from);
        println!(
            "    events[{}] {sender} RST_STREAM code {}",
            reset.event_index, reset.error_code
        );
        if r.grpc_status.is_some() {
            println!("    Reset after terminal status; the RPC result still counts once.");
        }
    }
    if let Some(reason) = stream.and_then(super::http2::pending_reason) {
        println!("    HTTP/2 at trace end: {reason}.");
    }
    for (name, side) in [("client", &r.client), ("server", &r.server)] {
        match &side.partial {
            Some(Partial::Prefix {
                started_at,
                prefix_octets,
            }) => {
                println!(
                    "    {name} partial message from events[{started_at}]: {prefix_octets}/5 prefix octets"
                );
            }
            Some(Partial::Body {
                started_at,
                received_octets,
                message_octets,
                ..
            }) => {
                println!(
                    "    {name} partial message from events[{started_at}]: {received_octets}/{message_octets} body octets"
                );
            }
            None => {}
        }
    }
}

pub(super) fn render_coverage(report: &Report) {
    let transport = &report.transport;
    let totals = &transport.totals;
    let resets = if transport.source_kind == "http2_server_frames" {
        format!(
            "server resets {}; client not captured",
            totals.server.resets
        )
    } else {
        format!(
            "client/server resets {}/{}",
            totals.client.resets, totals.server.resets
        )
    };
    println!(
        "  HTTP/2: {} connections, {} stream IDs within sockets; {resets}",
        report.connections, totals.streams
    );
    let Some(s) = &report.exchange_summary else {
        println!(
            "  Transport only: no verified gRPC request markers or terminal codes. HTTP 200 alone is not RPC success."
        );
        println!(
            "  Supply an independent grpc_exchange_trace for request and message associations."
        );
        super::http2::render_transport(transport);
        return;
    };
    println!(
        "  {} requests: grpc-status 0: {}; nonzero: {} (HTTP 200 with nonzero grpc-status: {}); trailers-only: {}",
        s.requests.len(),
        s.status_ok,
        s.status_error,
        s.http_200_rpc_errors,
        s.trailers_only
    );
    println!(
        "  Reset without status: {}; missing status: {}; pending: {}; ambiguous: {}; unlinked markers: {}",
        s.reset_without_status,
        s.missing_status,
        s.pending,
        s.ambiguous,
        s.unlinked.len()
    );
    if let Some(check) = &report.completion_check {
        super::comparison(check, "linked terminal grpc-status, including errors");
    }
    if s.missing_status != 0 || s.pending != 0 || s.reset_without_status != 0 {
        println!(
            "  Only linked terminal grpc-status values count. A reset, missing status or open call does not establish capture loss."
        );
    }
    if let Some(t) = &transport.exchange_summary {
        println!(
            "  Peak open requests on one socket: {}; association issues: {}; credit conflicts: {}; HTTP/2 still pending: {}",
            t.peak_open_requests, t.association_issues, t.credit_conflicts, t.pending
        );
    }
    activity("Client", &s.client);
    activity("Server", &s.server);
}

pub(super) fn render(report: &Report) {
    let label = super::verdict(&report.assessment, "no RPC observations", "gaps");
    println!("gRPC evidence: {label} ({})", report.source_kind);
    render_coverage(report);
    let Some(s) = &report.exchange_summary else {
        return;
    };
    println!(
        "  Requests with multiple messages: client {}, server {}, both {}",
        s.repeated_client, s.repeated_server, s.repeated_both
    );
    for item in super::preview::varied(&s.unlinked, [4], |item| (0, item.issue)) {
        let i = item.connection_index;
        let j = item.event_index;
        let why = match item.issue {
            Issue::Unmatched => "no matching request",
            Issue::AfterReset => "after reset",
            Issue::AfterEnd => "after END_STREAM",
            Issue::StreamIdReuse => "reused stream ID",
            Issue::OutOfOrder => "out of order",
            Issue::WrongStage => "wrong stage",
        };
        let code = item
            .grpc_status
            .map_or_else(|| "none".into(), |code| code.to_string());
        println!(
            "  Unlinked connections[{i}].events[{j}]: {} stream {} ({why}), grpc-status {code}, {} message headers",
            sender(item.from),
            item.stream_id,
            item.message_headers.len()
        );
    }
    let stream = |i: usize| {
        report
            .transport
            .exchange_summary
            .as_ref()
            .and_then(|t| t.requests.get(i))
    };
    for (n, r) in super::preview::varied(s.requests.iter().enumerate(), [4; 4], |&(i, r)| {
        let h2 = stream(i);
        (
            priority(r, h2),
            (
                r.outcome,
                r.reset.is_some(),
                h2.and_then(super::http2::pending_reason),
                r.client.partial.as_ref().map(std::mem::discriminant),
                r.server.partial.as_ref().map(std::mem::discriminant),
            ),
        )
    }) {
        request(n, r, stream(n));
    }
    println!(
        "  Counts describe observed messages, not the service definition. Use --json for all indexes."
    );
}
