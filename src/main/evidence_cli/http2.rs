use gewyvern::evidence::http2::{
    Activity, Credit, Frame, InputError, Issue, MAX_REPORT_BYTES, Observation, PendingEnds,
    PushSettings, Report, Request, Side, State,
};

pub(super) const HELP: &str =
    "gewyvern evidence http2 --report REPORT.json [--client-completed N] [--json | --review-json]
  Read a saved capture-http2 v1 report (all four modes) or an independent
  http2_exchange_trace v1 with ordered request and response header markers.
  Group by socket and stream. Capture directions have no shared clock.
  --client-completed N: ordered trace only. Count requests with both ends
  observed in the same window, including errors. A difference is not a loss count.
  Grants are for the peer, not proof of a stall or recovery. END_STREAM is one half.
  No capture, HTTP requests, runtime configuration or state writes.
  Exit 0: observed, including resets; 3: gaps or no observations; 2: input error.";

pub(super) fn explain(err: InputError) -> String {
    match err {
        InputError::TooLarge => format!("HTTP/2 report exceeds {MAX_REPORT_BYTES} bytes"),
        InputError::InvalidReport => {
            "expected a capture-http2 v1 report or an ordered http2_exchange_trace v1 file".into()
        }
        InputError::InvalidConnection(i) => {
            format!("inconsistent HTTP/2 direction or accounting at connections[{i}]")
        }
        InputError::InvalidEvent(i, j) => {
            format!("inconsistent HTTP/2 frame at connections[{i}], events[{j}] in its source list")
        }
        InputError::InconsistentCoverage => {
            "inconsistent HTTP/2 coverage: check map capacity, incomplete, counters and directions"
                .into()
        }
        InputError::OrderedTraceRequired => "--client-completed requires an ordered http2_exchange_trace; directional captures cannot verify requests".into(),
    }
}

fn activity(name: &str, a: &Activity) {
    let d = a.data;
    println!(
        "  {name}: {} DATA frames, {} body + {} padding = {} flow octets; {} END_STREAM, {} RST_STREAM, {} GOAWAY, {} promises",
        d.frames,
        d.data_octets,
        d.padding_overhead_octets,
        d.flow_controlled_octets,
        a.end_streams,
        a.resets,
        a.goaways,
        a.promises
    );
    println!(
        "  {name} grants to peer: connection {} / streams {} octets; {} initial-window settings",
        a.connection_grants.increment_octets,
        a.stream_grants.increment_octets,
        a.initial_window_settings
    );
}

struct Point<'a> {
    list: &'static str,
    index: usize,
    from: Side,
    frame: &'a Frame,
    issue: Option<&'a Issue>,
    credit: Option<&'a Credit>,
}

fn points(row: &Observation) -> impl Iterator<Item = Point<'_>> {
    let capture = [
        (Side::Server, "server.", &row.server),
        (Side::Client, "client.", &row.client),
    ]
    .into_iter()
    .flat_map(|(from, list, lane)| {
        lane.iter()
            .flat_map(|d| &d.events)
            .enumerate()
            .map(move |(index, frame)| Point {
                list,
                index,
                from,
                frame,
                issue: None,
                credit: None,
            })
    });
    let trace = row
        .events
        .iter()
        .flatten()
        .enumerate()
        .map(|(index, e)| Point {
            list: "",
            index,
            from: e.from,
            frame: &e.frame,
            issue: e.issue.as_ref(),
            credit: e.modeled_credit_after.as_ref(),
        });
    capture.chain(trace)
}

impl Point<'_> {
    fn priority(&self) -> usize {
        if self.issue.is_some() || self.credit.is_some_and(|c| c.conflict) {
            0
        } else {
            match self.frame {
                Frame::RstStream { .. } | Frame::Goaway { .. } | Frame::PushPromise { .. } => 1,
                Frame::SettingsInitialWindowSize { .. } | Frame::WindowUpdate { .. } => 2,
                _ => 3,
            }
        }
    }

    fn print(&self, i: usize) {
        let end = |flag| if flag { " END_STREAM" } else { "" };
        let detail = match *self.frame {
            Frame::RstStream {
                stream_id,
                error_code,
            } => format!(
                "RST_STREAM stream {stream_id} code {error_code}{}",
                if error_code == 8 { " CANCEL" } else { "" }
            ),
            Frame::Goaway {
                last_stream_id,
                error_code,
            } => format!("GOAWAY last stream {last_stream_id} code {error_code}"),
            Frame::PushPromise {
                parent_stream_id,
                promised_stream_id,
            } => format!("PUSH_PROMISE stream {parent_stream_id} -> {promised_stream_id}"),
            Frame::EndStream {
                stream_id,
                ref frame,
            } => format!("stream {stream_id} {frame} END_STREAM"),
            Frame::Data {
                stream_id,
                data_octets,
                flow_controlled_octets,
                end_stream,
            } => format!(
                "stream {stream_id} DATA {data_octets} body / {flow_controlled_octets} flow{}",
                end(end_stream)
            ),
            Frame::WindowUpdate {
                stream_id: 0,
                increment_octets,
            } => format!("WINDOW_UPDATE connection +{increment_octets}"),
            Frame::WindowUpdate {
                stream_id,
                increment_octets,
            } => format!("WINDOW_UPDATE stream {stream_id} +{increment_octets}"),
            Frame::SettingsInitialWindowSize {
                initial_window_octets,
                delta_octets,
            } => format!("SETTINGS_INITIAL_WINDOW_SIZE {initial_window_octets} ({delta_octets:+})"),
            Frame::RequestHeaders {
                stream_id,
                end_stream,
            } => format!("stream {stream_id} request headers{}", end(end_stream)),
            Frame::ResponseHeaders {
                stream_id,
                status,
                end_stream,
            } => format!(
                "stream {stream_id} response headers {status}{}",
                end(end_stream)
            ),
            Frame::Trailers { stream_id } => format!("stream {stream_id} trailers END_STREAM"),
        };
        let mut suffix = self
            .issue
            .map_or_else(String::new, |issue| format!(" {issue:?}"));
        if let Some(c) = self.credit {
            suffix.push_str(&format!(
                "; model {:?} connection {}",
                c.sender, c.connection_octets
            ));
            if let Some(n) = c.stream_octets {
                suffix.push_str(&format!(", stream {n}"));
            }
            if let Some(s) = &c.adjusted_streams {
                suffix.push_str(&format!(
                    ", {} sending halves: {} negative, {} zero; lowest stream {} = {}, highest stream {} = {}",
                    s.open, s.negative, s.zero, s.lowest_stream_id, s.lowest_octets, s.highest_stream_id, s.highest_octets
                ));
            }
            if c.conflict {
                suffix.push_str(" (credit conflict)");
            }
        }
        println!(
            "  connections[{i}].{}events[{}] {:?} {detail}{suffix}",
            self.list, self.index, self.from
        );
    }
}

pub(super) fn pending_reason(request: &Request) -> Option<&'static str> {
    Some(match request.pending_ends? {
        PendingEnds::Both => "neither request nor response end observed",
        PendingEnds::Request => "response ended; request end not observed",
        PendingEnds::Response if request.status.is_none() => {
            "request ended; no final response headers observed"
        }
        PendingEnds::Response => "request ended; response end not observed",
    })
}

fn request_detail(n: usize, request: &Request) {
    let status = request
        .status
        .map_or_else(|| "unknown".to_string(), |code| code.to_string());
    println!(
        "  request[{n}] connections[{}].events[{}] stream {}: {:?}, status {status}",
        request.connection_index, request.request_headers_at, request.stream_id, request.state
    );
    if let Some(reason) = pending_reason(request) {
        println!("    At trace end: {reason}.");
    }
    if let Some(j) = request.reset_at {
        let effect = match request.state {
            State::Complete => "after both ends; completion retained",
            State::ResponseEndedThenReset => "after response end; no request end observed",
            _ => "before response end; not a completion",
        };
        println!("    RST_STREAM at events[{j}] {effect}.");
    }
}

fn gap_labels(row: &Observation) -> (&str, &str, &str) {
    let push = match &row.push_settings {
        Some(PushSettings::Unavailable {}) => ", push unavailable",
        Some(PushSettings::UnmatchedAck {}) => ", push unmatched_ack",
        Some(PushSettings::InvalidMapRecord {}) => ", push invalid_map_record",
        _ => "",
    };
    (
        row.server.as_ref().map_or("not captured", |d| &d.outcome),
        row.client.as_ref().map_or("not captured", |d| &d.outcome),
        push,
    )
}

fn capture_coverage(report: &Report) {
    const LIMIT: usize = 4;
    println!("  Capture: no request headers, HTTP statuses or cross-direction ordering.");
    if report.incomplete != Some(true) {
        return;
    }
    let gaps = &report.gap_connection_indexes;
    if gaps.is_empty() {
        println!("  Capture incomplete: counters only; no affected connection can be identified.");
    } else {
        println!(
            "  Capture incomplete: affected connection rows: {}. Counters are not request counts.",
            gaps.len()
        );
    }
    let examples = super::preview::varied(gaps, [LIMIT], |&&i| {
        (0, gap_labels(&report.observations[i]))
    });
    for &i in examples {
        let row = &report.observations[i];
        let (server, client, push) = gap_labels(row);
        println!("  connections[{i}] gap: server {server}, client {client}{push}");
        for (sender, lane) in [("server", &row.server), ("client", &row.client)] {
            if let Some(delta) = lane.as_ref().and_then(|d| d.sequence_context.as_ref()) {
                println!(
                    "    {sender} sequence: offset {} bytes from expected; {} payload bytes. Cause unknown.",
                    delta.delta_from_expected, delta.payload_octets
                );
            }
        }
    }
    if gaps.len() > LIMIT {
        println!("  Use --json for all affected connections.");
    }
    if let Some(c) = &report.counters {
        super::tcp_counters(c);
    }
}

fn render_coverage(report: &Report) {
    let Some(s) = &report.exchange_summary else {
        return capture_coverage(report);
    };
    println!(
        "  Ordered trace: {} requests; peak open on one socket: {}; multiplexed sockets: {}",
        s.requests.len(),
        s.peak_open_requests,
        s.multiplexed_connections
    );
    println!(
        "  Both ends: {}; reset: {}; response ended then reset: {}; pending: {}; ambiguous: {}; association issues: {}; credit conflicts: {}",
        s.complete,
        s.reset,
        s.response_ended_then_reset,
        s.pending,
        s.ambiguous,
        s.association_issues,
        s.credit_conflicts
    );
    if let Some(check) = &report.completion_check {
        super::comparison(check, "both HTTP/2 ends observed");
    }
    if s.pending != 0 || s.ambiguous != 0 {
        println!("  Unresolved at trace end does not prove a timeout or a capture failure.");
    }
    for (n, r) in super::preview::varied(s.requests.iter().enumerate(), [5, 4], |&(_, r)| {
        (
            usize::from(r.state == State::Complete),
            (r.state, pending_reason(r), r.reset_at.is_some()),
        )
    }) {
        request_detail(n, r);
    }
}

fn render_events(report: &Report, limits: [usize; 4]) {
    let stream = report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, row)| points(row).map(move |event| (i, event)));
    let selected = super::preview::varied(stream, limits, |(_, point)| {
        // The transport view has four terminal slots: keep one reset per
        // sender alongside GOAWAY and PUSH_PROMISE, before repeated examples.
        let reset_from = matches!(point.frame, Frame::RstStream { .. }).then_some(point.from);
        (
            point.priority(),
            (std::mem::discriminant(point.frame), reset_from, point.issue),
        )
    });
    for (i, event) in selected {
        event.print(i);
    }
}

/// Keep issues and terminal frames in a transport-only view without
/// inventing an RPC or export association.
pub(super) fn render_transport(report: &Report) {
    render_coverage(report);
    render_events(report, [4, 4, 0, 0]);
}

pub(super) fn render(report: &Report) {
    let label = super::verdict(&report.assessment, "no observations", "gaps");
    let t = &report.totals;
    println!("HTTP/2 evidence: {label} ({})", report.source_kind);
    println!(
        "  Connections: {}; stream IDs within sockets: {}; multi-stream sockets: {}; interleaved DATA: {}",
        report.connections, t.streams, t.multi_stream_connections, t.interleaved_data_connections
    );
    activity("Server", &t.server);
    if report.source_kind != "http2_server_frames" {
        activity("Client", &t.client);
    }
    render_coverage(report);
    render_events(report, [5, 5, 6, 6]);
    println!(
        "  Examples grouped by priority. END_STREAM closes one half. Credit is not proof of a stall. Use --json for all indexes."
    );
}
