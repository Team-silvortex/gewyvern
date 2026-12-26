use gewyvern::evidence::Assessment;
use gewyvern::evidence::http2::{
    Activity, Credit, Frame, InputError, Issue, MAX_REPORT_BYTES, Observation, Report, Side, State,
};

pub(super) const HELP: &str = "gewyvern evidence http2 --report REPORT.json [--json]
  Read a saved capture-http2 v1 report (all four modes) or an independent
  http2_exchange_trace v1 with ordered request and response header markers.
  Group by socket and stream. Capture directions have no shared clock.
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
    fn priority(&self) -> u8 {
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

pub(super) fn render(report: &Report) {
    let label = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps => "gaps; check directions and unresolved exchanges",
        Assessment::NoObservations => "no observations",
    };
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
    if let Some(s) = &report.exchange_summary {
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
        let requests = s.requests.iter().enumerate();
        for (n, r) in requests
            .clone()
            .filter(|(_, r)| r.state != State::Complete)
            .take(5)
            .chain(requests.filter(|(_, r)| r.state == State::Complete).take(4))
        {
            let status = r
                .status
                .map_or_else(|| "unknown".to_string(), |code| code.to_string());
            println!(
                "  request[{n}] connections[{}].events[{}] stream {}: {:?}, status {status}",
                r.connection_index, r.request_headers_at, r.stream_id, r.state
            );
        }
    } else {
        println!("  Capture: no request headers, HTTP statuses or cross-direction ordering.");
        if report.incomplete == Some(true) {
            for &i in report.gap_connection_indexes.iter().take(4) {
                let row = &report.observations[i];
                let outcome = |d: &Option<gewyvern::evidence::http2::Direction>| {
                    d.as_ref()
                        .map_or("not captured".to_string(), |d| d.outcome.clone())
                };
                println!(
                    "  connections[{i}] gap: server {}, client {}{}",
                    outcome(&row.server),
                    outcome(&row.client),
                    if row.outcome == "incomplete" && row.push_settings.is_some() {
                        ", push join unavailable"
                    } else {
                        ""
                    }
                );
            }
            if let Some(c) = &report.counters {
                println!(
                    "  TCP: {} unanchored, {} missing cookie, {} admission failures, {} invalid packets",
                    c.unanchored_payload_packets,
                    c.missing_cookie,
                    c.admission_failures,
                    c.invalid_packets
                );
            }
        }
    }
    for (priority, limit) in [5, 5, 6, 6].into_iter().enumerate() {
        for (i, event) in report
            .observations
            .iter()
            .enumerate()
            .flat_map(|(i, row)| points(row).map(move |event| (i, event)))
            .filter(|(_, point)| usize::from(point.priority()) == priority)
            .take(limit)
        {
            event.print(i);
        }
    }
    println!(
        "  Examples grouped by priority. END_STREAM closes one half. Credit is not proof of a stall. Use --json for all indexes."
    );
}
