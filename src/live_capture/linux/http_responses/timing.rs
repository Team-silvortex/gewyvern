use super::*;

mod rolling;
pub use rolling::observe_http_rolling_timing;

const CAP: usize = 8;

#[derive(Default)]
#[repr(C)]
struct Frames {
    codes: [u32; CAP],
    first_ns: [u64; CAP],
    headers_ns: [u64; CAP],
    end_ns: [u64; CAP],
    // Request end sequence or the ACK on the first response byte.
    edges: [u32; CAP],
    headers: [u32; CAP],
    finals: u32,
    rejected_meta: u32,
    last_payload_ns: u64,
    last_segment_len: u32,
    repeated_request_segments: u32,
}
type Timed = Flow<Frames>;
const _: () = assert!(size_of::<Timed>() == 392);

impl Frames {
    // Only read completed slots, including a close-delimited final confirmed by FIN.
    fn durations(&self, i: usize) -> Result<(u64, u64), &'static str> {
        let first = self.first_ns[i];
        let headers = self.headers_ns[i];
        let end = self.end_ns[i];
        if first == 0 || (i > 0 && first < self.end_ns[i - 1]) || headers < first || end < headers {
            return Err("invalid_map_record");
        }
        Ok((headers - first, end - headers))
    }
}

#[derive(serde::Serialize)]
struct Transaction {
    method: &'static str,
    interim_statuses: Vec<u32>,
    status: Option<u32>,
    reuse_idle_ns: Option<u64>,
    request_headers_ns: u64,
    request_body_ns: u64,
    final_ttfb_ns: Option<u64>,
    response_headers_ns: Option<u64>,
    response_body_ns: Option<u64>,
}

#[derive(serde::Serialize)]
struct Upload {
    method: &'static str,
    interim_statuses: Vec<u32>,
    #[serde(flatten)]
    progress: Value,
}

const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

fn method_name(code: u32) -> Result<&'static str, &'static str> {
    if !code.is_power_of_two() {
        return Err("invalid_map_record");
    }
    METHODS
        .get(code.trailing_zeros() as usize)
        .copied()
        .ok_or("invalid_map_record")
}

type Correlation = (&'static str, Vec<Transaction>, Option<Upload>);

fn correlate(client: &Timed, server: &Timed) -> Result<Correlation, &'static str> {
    if client.port != server.port {
        return Err("conflicting");
    }
    for row in [client, server] {
        if let Some(why @ ("conflicting" | "sequence_discontinuity" | "invalid_map_record")) =
            row.fault()
        {
            return Err(why);
        }
        if row.count as usize > CAP {
            return Err("invalid_map_record");
        }
    }
    let mut transactions = Vec::with_capacity(client.count as usize);
    let mut previous_end = 0;
    let req = &client.frames;
    let res = &server.frames;
    // At most 8 * (16 MiB + 8 KiB) per direction, well below a sequence wrap.
    let offset = |seq: u32| seq.wrapping_sub(client.origin);
    for i in 0..client.count as usize {
        let method = method_name(req.codes[i])?;
        let headers = offset(req.headers[i]);
        let end = offset(req.edges[i]);
        if headers <= previous_end || headers > end || end > offset(client.next) {
            return Err("invalid_map_record");
        }
        previous_end = end;
        let (request_headers_ns, request_body_ns) = req.durations(i)?;
        transactions.push(Transaction {
            method,
            interim_statuses: Vec::new(),
            status: None,
            reuse_idle_ns: None,
            request_headers_ns,
            request_body_ns,
            final_ttfb_ns: None,
            response_headers_ns: None,
            response_body_ns: None,
        });
    }

    // A complete header can reserve a slot for 100 Continue before there is
    // a completed request. Never start a final-response timer for this slot.
    let mut upload = if let Some(progress) = client.framed_body_progress() {
        let headers = offset(
            *req.headers
                .get(transactions.len())
                .ok_or("invalid_map_record")?,
        );
        if headers <= previous_end
            || headers > offset(client.next)
            || (client.framing == CL
                && offset(client.next) - headers != client.decoded - client.left)
        {
            return Err("invalid_map_record");
        }
        Some(Upload {
            method: method_name(client.status)?,
            interim_statuses: Vec::new(),
            progress,
        })
    } else {
        None
    };
    let tail = server.response_tail(&res.codes);
    let eof = usize::from(tail == Ok(true));
    let count = server.count as usize + eof;
    if count > CAP || tail == Err("invalid_map_record") {
        return Err("invalid_map_record");
    }
    let mut index = 0;
    for i in 0..count {
        let code = res.codes[i];
        if !(100..=599).contains(&code) || code == 101 {
            return Err("invalid_map_record");
        }
        if index == transactions.len() && (code >= 200 || upload.is_none()) {
            return Ok(("unmatched_response", transactions, None));
        }
        // 100 Continue may precede the body. A final response must cover the
        // whole request, and only that response advances the pipeline.
        let required = if code < 200 {
            req.headers[index]
        } else {
            req.edges[index]
        };
        let ack = offset(res.edges[i]);
        if ack < offset(required) || ack > offset(client.next).saturating_add(1) {
            return Ok(("unmatched_response", transactions, None));
        }
        if code < 200 {
            res.durations(i)?;
            if let Some(tx) = transactions.get_mut(index) {
                tx.interim_statuses.push(code);
            } else if let Some(active) = &mut upload {
                active.interim_statuses.push(code);
            }
            continue;
        }
        let Some(elapsed) = res.first_ns[i].checked_sub(req.end_ns[index]) else {
            return Ok(("unmatched_response", transactions, None));
        };
        let (headers_ns, body_ns) = res.durations(i)?;
        let tx = &mut transactions[index];
        tx.status = Some(code);
        tx.final_ttfb_ns = Some(elapsed);
        tx.response_headers_ns = Some(headers_ns);
        tx.response_body_ns = Some(body_ns);
        index += 1;
        // Overlapping requests are pipelined, not idle. The next request
        // need not have received its own response to establish this gap.
        if let Some(next) = transactions.get_mut(index) {
            next.reuse_idle_ns = req.first_ns[index].checked_sub(res.end_ns[i]);
        }
    }
    if index != res.finals as usize + eof {
        return Err("invalid_map_record");
    }
    let outcome = match client.fault().or_else(|| tail.err()) {
        Some(why) => why,
        None if client.partial() => "partial_request",
        None if eof == 0 && server.partial() => "partial_response",
        None if transactions.is_empty() => "no_request",
        None if index < transactions.len() => "awaiting_final",
        None if eof != 0 => "close_delimited",
        None => "framed",
    };
    Ok((outcome, transactions, upload))
}

// Report wire evidence, not the application's timeout or cancellation policy.
fn pending_signal(
    client: &Timed,
    server: &Timed,
    outcome: &str,
    has_upload: bool,
) -> Option<&'static str> {
    if matches!(
        outcome,
        "awaiting_final" | "partial_response" | "awaiting_eof" | "reset_before_eof"
    ) || (outcome == "partial_request" && has_upload)
    {
        return match (client.closed, server.closed) {
            (4 | 5, 4 | 5) => Some("both_reset"),
            (4 | 5, 0 | 1) => Some("client_reset"),
            (0 | 1, 4 | 5) => Some("server_reset"),
            (0 | 1, 1) => Some("server_fin"),
            (1, 0) => Some("client_fin_only"),
            (0, 0) => Some("open_at_stop"),
            _ => None,
        };
    }
    // UNMATCHED alone can also mean a stray reply. Require a final
    // header whose first byte acknowledged headers but not the whole upload.
    if outcome != "unmatched_response"
        || server.fault() != Some("unmatched_response")
        || client.fault().is_some()
        || !(200..=599).contains(&server.status)
    {
        return None;
    }
    let i = server.frames.finals as usize;
    let j = server.count as usize;
    let offset = |seq: u32| seq.wrapping_sub(client.origin);
    let ack = offset(*server.frames.edges.get(j)?);
    let headers = offset(*client.frames.headers.get(i)?);
    let previous = if i == 0 {
        0
    } else {
        offset(client.frames.edges[i - 1])
    };
    let first = server.frames.first_ns[j];
    if headers <= previous
        || ack < headers
        || ack > offset(client.next)
        || first == 0
        || first < client.frames.headers_ns[i]
    {
        return None;
    }
    let early = if i < client.count as usize {
        ack < offset(client.frames.edges[i]) && first < client.frames.end_ns[i]
    } else {
        i == client.count as usize && has_upload
    };
    early.then_some(if server.status >= 400 {
        "early_error_headers"
    } else {
        "early_final_headers"
    })
}

// A connection can have two active phases: e.g. a response body and a
// later pipelined upload. Quiet time is connection-wide, not a timeout.
fn open_state(
    client: &Timed,
    server: &Timed,
    outcome: &str,
    has_upload: bool,
    has_body: bool,
    window: tcp_observer::CaptureWindow,
) -> Option<Value> {
    if client.closed != 0 || server.closed != 0 {
        return None;
    }
    let mut phases = Vec::with_capacity(2);
    match outcome {
        "framed" => phases.push("idle"),
        "awaiting_eof" => phases.push("awaiting_eof"),
        "awaiting_final" | "partial_request" | "partial_response" => {
            if server.partial() {
                phases.push(if has_body {
                    "response_body"
                } else {
                    "response_headers"
                });
            } else if server.frames.finals < client.count {
                phases.push("awaiting_final");
            }
        }
        _ => return None,
    }
    if client.partial() {
        phases.push(if has_upload {
            "upload"
        } else {
            "request_headers"
        });
    }
    let mut state = json!({"phases":phases});
    let latest = client
        .frames
        .last_payload_ns
        .max(server.frames.last_payload_ns);
    if let Some((start, end)) = window
        && latest != 0
        && (start..=end).contains(&latest)
    {
        state["quiet_ns"] = json!(end - latest);
    }
    Some(state)
}

fn pair(
    cookie: u64,
    server: Option<Timed>,
    client: Option<Timed>,
    window: tcp_observer::CaptureWindow,
) -> (Value, bool) {
    pair_with(cookie, server, client, window, |_, _| {})
}

fn pair_with(
    cookie: u64,
    server: Option<Timed>,
    client: Option<Timed>,
    window: tcp_observer::CaptureWindow,
    observe: impl FnOnce(&str, &mut [Transaction]),
) -> (Value, bool) {
    let port = client.as_ref().or(server.as_ref()).map(|row| row.port);
    let (outcome, mut transactions, upload) = match (&client, &server) {
        (Some(c), Some(s)) => correlate(c, s).unwrap_or_else(|why| (why, Vec::new(), None)),
        _ => ("missing_direction", Vec::new(), None),
    };
    observe(outcome, &mut transactions);
    let mut row = json!({
        "socket_cookie":cookie.to_string(), "local_port":port, "outcome":outcome,
        "transactions":transactions
    });
    if let (Some(c), Some(s)) = (&client, &server) {
        if c.frames.repeated_request_segments != 0 && !transactions.is_empty() {
            row["repeated_request_segments"] = json!(c.frames.repeated_request_segments);
        }
        // LIMIT also covers body and metadata sizes. The kernel checks the
        // slot before parsing the next byte, so only a full table plus LIMIT
        // proves that more payload arrived after the last available frame.
        if outcome == "limit_reached" {
            let exceeded =
                |flow: &Timed| flow.count as usize == CAP && flow.fault() == Some("limit_reached");
            let (request, response) = (exceeded(c), exceeded(s));
            if request || response {
                row["frame_limit"] = json!({
                    "per_direction": CAP, "request": request, "response": response
                });
            }
        }
        if outcome == "sequence_discontinuity" {
            for (direction, flow) in [("client", c), ("server", s)] {
                if flow.fault() == Some("sequence_discontinuity") {
                    let meta = flow.frames.rejected_meta;
                    row["sequence_context"][direction] = json!({
                        "delta_from_expected": flow.candidates as i32,
                        "payload_octets": meta & 0xffff,
                        "tcp_flags": (meta >> 16) & 0xff,
                        "previous_close_flags": meta >> 24
                    });
                }
            }
        }
        if let Some(signal) = pending_signal(c, s, outcome, upload.is_some()) {
            row["pending_signal"] = json!(signal);
        }
        // A later pipelined upload can overlap an earlier response body.
        let response = if outcome == "partial_request" && s.partial() {
            s.framed_body_progress()
        } else {
            s.body_progress(outcome)
        };
        if let Some(state) = open_state(c, s, outcome, upload.is_some(), response.is_some(), window)
        {
            row["open_state"] = state;
        }
        if let Some(progress) = response {
            row["body_progress"] = progress;
        }
        if let Some(progress) = upload {
            row["upload_progress"] = json!(progress);
        }
    }
    (row, incomplete(outcome))
}

fn timing_spec(code: &'static str) -> tcp_observer::Spec {
    const HEADERS: &[(&str, &str)] = &[
        tcp_observer::STREAM_HEADERS[0],
        (
            "http_responses.bpf.c",
            include_str!("../../../../ebpf/production/http_responses.bpf.c"),
        ),
    ];
    tcp_observer::Spec {
        kind: "http11_request_timing",
        code,
        headers: HEADERS,
        port_define: "HTTP_PORT",
        program: c"http_timed_in",
        rows: c"flows",
    }
}

/// HTTP/1.1 method and final-response timing, only for explicitly scoped clients.
pub fn observe_http_request_timing(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = timing_spec(include_str!(
        "../../../../ebpf/production/http_timing.bpf.c"
    ));
    let extra = tcp_observer::ClientEgress {
        program: c"http_timed_out",
        rows: c"client_flows",
        render_pair: pair,
    };
    // SAFETY: Both socket-cookie maps use the integer-only HTTP_TIMING layout.
    unsafe {
        tcp_observer::observe_scoped(
            spec,
            (path, port, seconds),
            stop,
            ready,
            |k, s| pair(k, Some(s), None, None),
            Some(extra),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pipeline() -> (Timed, Timed) {
        let mut client = Timed {
            origin: u32::MAX - 10,
            next: 59,
            count: 2,
            ..Timed::default()
        };
        client.frames.codes[..2].copy_from_slice(&[4, 2]);
        client.frames.headers[..2].copy_from_slice(&[9, 59]);
        client.frames.edges[..2].copy_from_slice(&[29, 59]);
        client.frames.first_ns[..2].copy_from_slice(&[10, 51]);
        client.frames.headers_ns[..2].copy_from_slice(&[20, 60]);
        client.frames.end_ns[..2].copy_from_slice(&[50, 60]);
        let mut server = Timed {
            count: 4,
            ..Timed::default()
        };
        server.frames.codes[..4].copy_from_slice(&[100, 103, 201, 404]);
        server.frames.edges[..4].copy_from_slice(&[9, 59, 59, 59]);
        server.frames.first_ns[..4].copy_from_slice(&[25, 80, 110, 170]);
        server.frames.headers_ns[..4].copy_from_slice(&[26, 81, 115, 180]);
        server.frames.end_ns[..4].copy_from_slice(&[26, 81, 150, 180]);
        server.frames.finals = 2;
        (client, server)
    }

    #[test]
    fn offline_evidence_tracks_rendered_fifo_waits_and_discontinuities() {
        for (count, fault, outcome, completed, pending) in [
            (4, 0, "framed", 2, 0),
            (3, 0, "awaiting_final", 1, 1),
            (3, 2, "malformed_frame", 1, 1),
            (4, 1, "sequence_discontinuity", 0, 0),
        ] {
            let (mut c, mut s) = pipeline();
            c.port = 43210;
            s.port = c.port;
            s.count = count;
            s.frames.finals = count - 2;
            s.fault = fault;
            let rendered = pair(81, Some(s), Some(c), None);
            let mut raw = tcp_observer::synthetic_report(
                timing_spec("").kind,
                "ipv4_loopback_client_bidirectional",
                rendered,
            );
            raw["timing_summary"] = crate::http::timing::summarize(&raw);
            let saved = crate::evidence::http::diagnose(&raw.to_string()).unwrap();
            assert_eq!(saved.observations[0]["outcome"], outcome);
            let summary = saved.timing_summary.unwrap();
            assert_eq!(summary["completed_requests"], completed);
            assert_eq!(summary["pending_requests"], pending);
            assert_eq!(
                summary["metrics"]["total_ns"]["p95_ns"],
                raw["timing_summary"]["metrics"]["total_ns"]["p95_ns"]
            );
            assert_eq!(saved.interim_responses, if completed > 0 { 2 } else { 0 });
        }
    }

    #[test]
    fn phase_intervals_skip_interims_and_distinguish_reuse_from_a_pipeline() {
        let (mut client, mut server) = pipeline();
        let (_, tx, _) = correlate(&client, &server).unwrap();
        assert_eq!(tx[0].request_headers_ns, 10);
        assert_eq!(tx[0].request_body_ns, 30);
        assert_eq!(tx[0].final_ttfb_ns, Some(60));
        assert_eq!(tx[0].response_headers_ns, Some(5));
        assert_eq!(tx[0].response_body_ns, Some(35));
        assert_eq!(tx[0].reuse_idle_ns, None);
        assert_eq!(tx[1].reuse_idle_ns, None);
        assert_eq!(tx[1].request_body_ns, 0);
        assert_eq!(tx[1].response_body_ns, Some(0));

        client.frames.first_ns[1] = 160;
        client.frames.headers_ns[1] = 165;
        client.frames.end_ns[1] = 165;
        server.frames.edges[1..3].fill(29);
        server.count = 3;
        server.frames.finals = 1;
        let (_, tx, _) = correlate(&client, &server).unwrap();
        assert_eq!(tx[1].reuse_idle_ns, Some(10));
        assert!(tx[1].response_headers_ns.is_none() && tx[1].response_body_ns.is_none());
        server.frames.end_ns[2] = 114;
        assert_eq!(
            correlate(&client, &server).err(),
            Some("invalid_map_record")
        );
    }

    #[test]
    fn repeated_request_segment_does_not_replace_first_completion() {
        let (mut c, s) = pipeline();
        c.frames.repeated_request_segments = 2;
        let (row, incomplete) = pair(99, Some(s), Some(c), None);
        assert!(!incomplete);
        assert_eq!(row["repeated_request_segments"], 2);
        assert_eq!(row["transactions"].as_array().unwrap().len(), 2);
        assert_eq!(row["transactions"][0]["request_body_ns"], 30);
        assert_eq!(row["transactions"][0]["final_ttfb_ns"], 60);
    }

    #[test]
    fn sequence_fault_reports_only_relative_metadata_and_withholds_exchanges() {
        let (c, mut s) = pipeline();
        s.fault = 1;
        s.candidates = (-7i32) as u32;
        s.frames.rejected_meta = 7 | (0x18 << 16) | (1 << 24);
        let (row, incomplete) = pair(1, Some(s), Some(c), None);
        assert!(incomplete);
        assert_eq!(row["outcome"], "sequence_discontinuity");
        assert_eq!(row["transactions"], json!([]));
        assert_eq!(
            row["sequence_context"],
            json!({"server":{
                "delta_from_expected":-7, "payload_octets":7, "tcp_flags":24, "previous_close_flags":1
            }})
        );
        let (mut c, server) = pipeline();
        c.fault = 1;
        c.candidates = 9;
        c.frames.rejected_meta = 0x11 << 16;
        let (row, _) = pair(2, Some(server), Some(c), None);
        assert_eq!(
            row["sequence_context"],
            json!({"client":{
                "delta_from_expected":9, "payload_octets":0, "tcp_flags":17, "previous_close_flags":0
            }})
        );
    }

    #[test]
    fn idle_requires_a_complete_exchange_and_no_fin_or_reset() {
        let (mut c, mut s) = pipeline();
        c.frames.last_payload_ns = 70;
        s.frames.last_payload_ns = 175;
        let window = Some((10, 200));
        assert_eq!(
            open_state(&c, &s, "framed", false, false, window),
            Some(json!({"phases":["idle"],"quiet_ns":25}))
        );
        for outcome in [
            "no_request",
            "unmatched_response",
            "conflicting",
            "limit_reached",
        ] {
            assert!(open_state(&c, &s, outcome, false, false, window).is_none());
        }
        for (a, b) in [(0, 1), (1, 0), (1, 1), (4, 0), (0, 5)] {
            c.closed = a;
            s.closed = b;
            assert!(open_state(&c, &s, "framed", false, false, window).is_none());
        }
    }

    #[test]
    fn open_phases_preserve_both_directions_and_use_only_in_window_payload_time() {
        let (mut c, mut s) = pipeline();
        c.metadata_bytes = 1;
        c.frames.last_payload_ns = 190;
        s.frames.last_payload_ns = 175;
        s.frames.finals = 1;
        let phases = |s: &Timed, bodies, window| {
            open_state(&c, s, "partial_request", bodies, bodies, window).unwrap()
        };
        let window = Some((10, 200));
        assert_eq!(
            phases(&s, true, window),
            json!({"phases":["awaiting_final","upload"],"quiet_ns":10})
        );
        s.metadata_bytes = 1;
        assert_eq!(
            phases(&s, true, window),
            json!({"phases":["response_body","upload"],"quiet_ns":10})
        );
        for invalid in [None, Some((195, 200)), Some((10, 180))] {
            assert_eq!(
                phases(&s, false, invalid),
                json!({"phases":["response_headers","request_headers"]})
            );
        }
    }

    #[test]
    fn pending_signals_preserve_completed_transactions_and_never_infer_a_timeout() {
        for (c, s, signal) in [
            (0, 0, "open_at_stop"),
            (1, 0, "client_fin_only"),
            (1, 1, "server_fin"),
            (0, 4, "server_reset"),
            (4, 0, "client_reset"),
            (5, 4, "both_reset"),
        ] {
            let (mut client, mut server) = pipeline();
            client.closed = c;
            server.closed = s;
            server.count = 3;
            server.frames.finals = 1;
            let (row, partial) = pair(7, Some(server), Some(client), None);
            assert!(partial);
            assert_eq!(row["outcome"], "awaiting_final");
            assert_eq!(row["pending_signal"], signal);
            assert_eq!(row["transactions"][0]["status"], 201);
            assert!(row["transactions"][1]["final_ttfb_ns"].is_null());
        }
    }

    #[test]
    fn early_final_needs_header_ack_and_precedes_upload_completion() {
        let (client, mut server) = pipeline();
        server.count = 0;
        server.frames.finals = 0;
        server.status = 413;
        server.fault = 7;
        for (ack, time, expected) in [
            (9, 25, true),
            (9, 0, false),
            (9, 19, false),
            (8, 25, false),
            (29, 25, false),
            (9, 50, false),
            (61, 25, false),
        ] {
            server.frames.edges[0] = ack;
            server.frames.first_ns[0] = time;
            assert_eq!(
                pending_signal(&client, &server, "unmatched_response", false).is_some(),
                expected
            );
        }
        server.frames.edges[0] = 9;
        server.frames.first_ns[0] = 25;
        for status in [103, 199, 200, 201, 304, 399, 400, 599, 600] {
            server.status = status;
            let expected = match status {
                200..=399 => Some("early_final_headers"),
                400..=599 => Some("early_error_headers"),
                _ => None,
            };
            assert_eq!(
                pending_signal(&client, &server, "unmatched_response", false),
                expected
            );
        }
        server.status = 413;
        server.raced = 1;
        let (row, _) = pair(7, Some(server), Some(client), None);
        assert!(row.get("pending_signal").is_none());
    }

    #[test]
    fn early_success_headers_do_not_complete_a_later_finished_upload() {
        let (client, mut server) = pipeline();
        server.count = 0;
        server.frames.finals = 0;
        server.status = 200;
        server.fault = 7;
        server.frames.edges[0] = client.frames.headers[0];
        let (row, incomplete) = pair(7, Some(server), Some(client), None);
        assert!(incomplete);
        assert_eq!(row["outcome"], "unmatched_response");
        assert_eq!(row["pending_signal"], "early_final_headers");
        assert!(row["transactions"][0]["status"].is_null());
        assert!(row["transactions"][0]["final_ttfb_ns"].is_null());
    }

    #[test]
    fn interim_during_upload_is_not_a_completed_request_even_across_wrap() {
        let mut client = Timed {
            origin: u32::MAX - 10,
            next: 4,
            status: 8,
            framing: CL,
            state: BODY,
            decoded: 9,
            left: 4,
            ..Timed::default()
        };
        client.frames.headers[0] = u32::MAX;
        let mut server = Timed {
            count: 1,
            ..Timed::default()
        };
        server.frames.codes[0] = 100;
        server.frames.first_ns[0] = 1;
        server.frames.headers_ns[0] = 2;
        server.frames.end_ns[0] = 2;
        server.frames.edges[0] = u32::MAX - 1;
        assert_eq!(correlate(&client, &server).unwrap().0, "unmatched_response");
        server.frames.edges[0] = u32::MAX;
        for (method, headers) in [(8, 0), (8, 5), (3, u32::MAX)] {
            client.status = method;
            client.frames.headers[0] = headers;
            assert_eq!(
                correlate(&client, &server).err(),
                Some("invalid_map_record")
            );
        }
        client.status = 8;
        let (row, partial) = pair(7, Some(server), Some(client), None);
        assert!(partial);
        assert_eq!(row["outcome"], "partial_request");
        assert_eq!(row["pending_signal"], "open_at_stop");
        assert_eq!(row["transactions"], json!([]));
        assert_eq!(
            row["upload_progress"],
            json!({
                "method":"PUT","interim_statuses":[100],"framing":"content_length",
                "phase":"data","observed_bytes":5,"remaining_bytes":4
            })
        );
    }

    #[test]
    fn method_bits_identify_only_exact_methods_without_changing_timing() {
        for (code, method) in [(8, "PUT"), (16, "PATCH"), (32, "DELETE"), (64, "OPTIONS")] {
            let (mut client, server) = pipeline();
            client.frames.codes[0] = code;
            let (outcome, tx, _) = correlate(&client, &server).unwrap();
            assert_eq!(outcome, "framed");
            assert_eq!(tx[0].method, method);
            assert_eq!(tx[0].interim_statuses, [100, 103]);
            assert_eq!(tx[0].status, Some(201));
            assert_eq!(tx[0].final_ttfb_ns, Some(60));
            assert_eq!(tx[1].method, "HEAD");
            assert_eq!(tx[1].final_ttfb_ns, Some(110));
        }
        for code in [0, 4 | 8, 16 | 32, 128] {
            let (mut client, server) = pipeline();
            client.frames.codes[0] = code;
            assert_eq!(
                correlate(&client, &server).err(),
                Some("invalid_map_record")
            );
        }
    }

    #[test]
    fn client_fin_does_not_confirm_a_response_or_release_its_time() {
        let (mut client, mut server) = pipeline();
        client.closed = 1;
        server.count = 2;
        server.frames.finals = 0;
        server.framing = UNTIL_FIN;
        server.status = 201;
        for (flags, expected) in [(0, "awaiting_eof"), (4, "reset_before_eof")] {
            server.closed = flags;
            let (outcome, tx, _) = correlate(&client, &server).unwrap();
            assert_eq!(outcome, expected);
            assert!(tx[0].status.is_none() && tx[0].final_ttfb_ns.is_none());
        }
        server.closed = 1;
        let (outcome, tx, _) = correlate(&client, &server).unwrap();
        assert_eq!(outcome, "awaiting_final");
        assert_eq!(tx[0].status, Some(201));
        assert_eq!(tx[0].final_ttfb_ns, Some(60));
        assert!(tx[1].status.is_none());
        client.count = 1;
        assert_eq!(correlate(&client, &server).unwrap().0, "close_delimited");
    }

    #[test]
    fn continue_before_upload_and_wrapped_pipeline_preserve_fifo() {
        let (client, server) = pipeline();
        let (outcome, tx, _) = correlate(&client, &server).unwrap();
        assert_eq!(outcome, "framed");
        assert_eq!(tx[0].interim_statuses, [100, 103]);
        assert_eq!(tx[0].final_ttfb_ns, Some(60));
        assert_eq!(tx[1].method, "HEAD");
        assert_eq!(tx[1].status, Some(404));
        assert_eq!(tx[1].final_ttfb_ns, Some(110));
    }

    #[test]
    fn inadequate_ack_or_reversed_clock_cannot_finish_a_request() {
        for (i, ack, t) in [(0, 8, 25), (2, 28, 110), (2, 61, 110), (2, 59, 49)] {
            let (client, mut server) = pipeline();
            server.frames.edges[i] = ack;
            server.frames.first_ns[i] = t;
            let (outcome, tx, _) = correlate(&client, &server).unwrap();
            assert_eq!(outcome, "unmatched_response");
            assert!(
                tx.iter()
                    .all(|t| t.status.is_none() && t.final_ttfb_ns.is_none())
            );
        }
    }

    #[test]
    fn frame_limit_needs_both_a_full_direction_and_an_actual_limit_stop() {
        for (request, response) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut client = Timed {
                count: CAP as u32,
                next: 81,
                fault: if request { 4 } else { 0 },
                ..Timed::default()
            };
            let mut server = Timed {
                count: CAP as u32,
                fault: if response { 4 } else { 0 },
                ..Timed::default()
            };
            server.frames.finals = CAP as u32;
            for i in 0..CAP {
                let edge = (i as u32 + 1) * 10;
                let start = i as u64 * 10 + 1;
                client.frames.codes[i] = 1;
                client.frames.headers[i] = edge;
                client.frames.edges[i] = edge;
                server.frames.codes[i] = 200;
                server.frames.edges[i] = edge;
                for (frames, time) in [(&mut client.frames, start), (&mut server.frames, start + 3)]
                {
                    frames.first_ns[i] = time;
                    frames.headers_ns[i] = time;
                    frames.end_ns[i] = time;
                }
            }
            let (row, incomplete) = pair(1, Some(server), Some(client), None);
            assert_eq!(incomplete, request || response);
            assert_eq!(row["transactions"].as_array().unwrap().len(), CAP);
            assert_eq!(row["transactions"][CAP - 1]["final_ttfb_ns"], 3);
            if incomplete {
                assert_eq!(row["outcome"], "limit_reached");
                assert_eq!(
                    row["frame_limit"],
                    json!({
                        "per_direction":8, "request":request, "response":response
                    })
                );
            } else {
                assert_eq!(row["outcome"], "framed");
                assert!(row.get("frame_limit").is_none());
            }
        }
        let (client, mut server) = pipeline();
        server.fault = 4;
        let (row, incomplete) = pair(1, Some(server), Some(client), None);
        assert!(incomplete);
        assert_eq!(row["outcome"], "limit_reached");
        assert!(row.get("frame_limit").is_none());
    }

    #[test]
    fn partial_tail_preserves_prior_result_but_stream_conflict_does_not() {
        let (mut client, mut server) = pipeline();
        server.count = 3;
        server.frames.finals = 1;
        server.metadata_bytes = 1;
        let (outcome, tx, _) = correlate(&client, &server).unwrap();
        assert_eq!(outcome, "partial_response");
        assert_eq!(tx[0].status, Some(201));
        assert!(tx[1].status.is_none() && tx[1].final_ttfb_ns.is_none());
        client.raced = 1;
        let (row, partial) = pair(4, Some(server), Some(client), None);
        assert!(partial);
        assert_eq!(row["outcome"], "conflicting");
        assert_eq!(row["transactions"], json!([]));
    }
}
