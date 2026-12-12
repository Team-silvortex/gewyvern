use super::*;

const CAP: usize = 8;

#[derive(Default)]
#[repr(C)]
struct Frames {
    codes: [u32; CAP],
    times: [u64; CAP],
    // Request end sequence or the ACK on the first response byte.
    edges: [u32; CAP],
    headers: [u32; CAP],
    finals: u32,
    reserved: u32,
}
type Timed = Flow<Frames>;
const _: () = assert!(size_of::<Timed>() == 248);

#[derive(serde::Serialize)]
struct Transaction {
    method: &'static str,
    interim_statuses: Vec<u32>,
    status: Option<u32>,
    final_ttfb_ns: Option<u64>,
}

fn correlate(
    client: &Timed,
    server: &Timed,
) -> Result<(&'static str, Vec<Transaction>), &'static str> {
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
        let method = match req.codes[i] {
            1 => "GET",
            2 => "HEAD",
            4 => "POST",
            8 => "PUT",
            16 => "PATCH",
            32 => "DELETE",
            64 => "OPTIONS",
            _ => return Err("invalid_map_record"),
        };
        let headers = offset(req.headers[i]);
        let end = offset(req.edges[i]);
        if headers <= previous_end || headers > end || end > offset(client.next) {
            return Err("invalid_map_record");
        }
        previous_end = end;
        transactions.push(Transaction {
            method,
            interim_statuses: Vec::new(),
            status: None,
            final_ttfb_ns: None,
        });
    }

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
        let Some(tx) = transactions.get_mut(index) else {
            return Ok(("unmatched_response", transactions));
        };
        // 100 Continue may precede the body. A final response must cover the
        // whole request, and only that response advances the pipeline.
        let required = if code < 200 {
            req.headers[index]
        } else {
            req.edges[index]
        };
        let ack = offset(res.edges[i]);
        if ack < offset(required) || ack > offset(client.next).saturating_add(1) {
            return Ok(("unmatched_response", transactions));
        }
        if code < 200 {
            tx.interim_statuses.push(code);
            continue;
        }
        let Some(elapsed) = res.times[i].checked_sub(req.times[index]) else {
            return Ok(("unmatched_response", transactions));
        };
        tx.status = Some(code);
        tx.final_ttfb_ns = Some(elapsed);
        index += 1;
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
    Ok((outcome, transactions))
}

fn pair(cookie: u64, server: Option<Timed>, client: Option<Timed>) -> (Value, bool) {
    let port = client.as_ref().or(server.as_ref()).map(|row| row.port);
    let (outcome, transactions) = match (&client, &server) {
        (Some(c), Some(s)) => correlate(c, s).unwrap_or_else(|why| (why, Vec::new())),
        _ => ("missing_direction", Vec::new()),
    };
    (
        json!({
            "socket_cookie":cookie.to_string(), "local_port":port, "outcome":outcome,
            "transactions":transactions
        }),
        incomplete(outcome),
    )
}

/// HTTP/1.1 method and final-response timing, only for explicitly scoped clients.
pub fn observe_http_request_timing(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    const HEADERS: &[(&str, &str)] = &[
        tcp_observer::STREAM_HEADERS[0],
        (
            "http_responses.bpf.c",
            include_str!("../../../../ebpf/production/http_responses.bpf.c"),
        ),
    ];
    let spec = tcp_observer::Spec {
        kind: "http11_request_timing",
        code: include_str!("../../../../ebpf/production/http_timing.bpf.c"),
        headers: HEADERS,
        port_define: "HTTP_PORT",
        program: c"http_timed_in",
        rows: c"flows",
    };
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
            |k, s| pair(k, Some(s), None),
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
        client.frames.times[..2].copy_from_slice(&[50, 60]);
        let mut server = Timed {
            count: 4,
            ..Timed::default()
        };
        server.frames.codes[..4].copy_from_slice(&[100, 103, 201, 404]);
        server.frames.edges[..4].copy_from_slice(&[9, 59, 59, 59]);
        server.frames.times[..4].copy_from_slice(&[25, 80, 110, 170]);
        server.frames.finals = 2;
        (client, server)
    }

    #[test]
    fn method_bits_identify_only_exact_methods_without_changing_timing() {
        for (code, method) in [(8, "PUT"), (16, "PATCH"), (32, "DELETE"), (64, "OPTIONS")] {
            let (mut client, server) = pipeline();
            client.frames.codes[0] = code;
            let (outcome, tx) = correlate(&client, &server).unwrap();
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
            let (outcome, tx) = correlate(&client, &server).unwrap();
            assert_eq!(outcome, expected);
            assert!(tx[0].status.is_none() && tx[0].final_ttfb_ns.is_none());
        }
        server.closed = 1;
        let (outcome, tx) = correlate(&client, &server).unwrap();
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
        let (outcome, tx) = correlate(&client, &server).unwrap();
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
            server.frames.times[i] = t;
            let (outcome, tx) = correlate(&client, &server).unwrap();
            assert_eq!(outcome, "unmatched_response");
            assert!(
                tx.iter()
                    .all(|t| t.status.is_none() && t.final_ttfb_ns.is_none())
            );
        }
    }

    #[test]
    fn partial_tail_preserves_prior_result_but_stream_conflict_does_not() {
        let (mut client, mut server) = pipeline();
        server.count = 3;
        server.frames.finals = 1;
        server.metadata_bytes = 1;
        let (outcome, tx) = correlate(&client, &server).unwrap();
        assert_eq!(outcome, "partial_response");
        assert_eq!(tx[0].status, Some(201));
        assert!(tx[1].status.is_none() && tx[1].final_ttfb_ns.is_none());
        client.raced = 1;
        let (row, partial) = pair(4, Some(server), Some(client));
        assert!(partial);
        assert_eq!(row["outcome"], "conflicting");
        assert_eq!(row["transactions"], json!([]));
    }
}
