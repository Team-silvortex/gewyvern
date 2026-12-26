use gewyvern::evidence::Assessment;
use gewyvern::evidence::grpc::{
    InputError, MAX_REPORT_BYTES, MessageTotals, Outcome, Partial, Report, Request, StatusSource,
};
use gewyvern::evidence::http2::{Issue, Side};

pub(super) const HELP: &str = "gewyvern evidence grpc --report REPORT.json [--json]
  Read a grpc_exchange_trace v1 with ordered HTTP/2 frames, gRPC request
  markers, message lengths and explicit terminal status. HTTP 200 alone
  is not RPC success. A reset is not a grpc-status.
  A capture-http2 report or http2_exchange_trace is transport evidence only.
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
    }
}

fn activity(name: &str, t: &MessageTotals) {
    println!(
        "  {name}: {} complete messages, {} body octets; {} compressed, {} empty, {} spanning DATA frames, {} partial",
        t.completed, t.message_octets, t.compressed, t.empty, t.spanning_frames, t.partial
    );
}

fn priority(request: &Request) -> u8 {
    match request.outcome {
        Outcome::StatusError if request.http_status == Some(200) => 0,
        Outcome::MissingStatus | Outcome::Ambiguous | Outcome::Pending => 1,
        _ if request.client.partial.is_some() || request.server.partial.is_some() => 1,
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

fn request(n: usize, r: &Request) {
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

pub(super) fn render(report: &Report) {
    let label = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps => "gaps",
        Assessment::NoObservations => "no RPC observations",
    };
    println!("gRPC evidence: {label} ({})", report.source_kind);
    let transport = &report.transport;
    println!(
        "  HTTP/2: {} connections, {} stream IDs within sockets; client/server resets {}/{}",
        report.connections,
        transport.totals.streams,
        transport.totals.client.resets,
        transport.totals.server.resets
    );
    let Some(s) = &report.exchange_summary else {
        println!(
            "  Transport only: no verified gRPC request markers or terminal codes. HTTP 200 alone is not RPC success."
        );
        println!(
            "  Supply an independent grpc_exchange_trace for request and message associations."
        );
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
    if let Some(t) = &transport.exchange_summary {
        println!(
            "  Peak open requests on one socket: {}; association issues: {}; credit conflicts: {}",
            t.peak_open_requests, t.association_issues, t.credit_conflicts
        );
    }
    activity("Client", &s.client);
    activity("Server", &s.server);
    println!(
        "  Requests with multiple messages: client {}, server {}, both {}",
        s.repeated_client, s.repeated_server, s.repeated_both
    );
    for item in s.unlinked.iter().take(4) {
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
    for level in 0..4 {
        for (n, r) in s
            .requests
            .iter()
            .enumerate()
            .filter(|(_, r)| priority(r) == level)
            .take(4)
        {
            request(n, r);
        }
    }
    println!(
        "  Counts describe observed messages, not the service definition. Use --json for all indexes."
    );
}
