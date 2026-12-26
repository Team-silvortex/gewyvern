use super::*;

#[repr(C)]
#[derive(Default)]
struct TimedFlow {
    base: Flow,
    times: [u64; 8],
    withheld: u32,
    reserved: u32,
}
const _: () = assert!(size_of::<TimedFlow>() == 288);
const HEADERS: &[(&str, &str)] = &[
    tcp_observer::STREAM_HEADERS[0],
    (
        "redis_request_timing.inc.c",
        include_str!("../../../../ebpf/production/redis_request_timing.inc.c"),
    ),
];

fn correlate(rx: &TimedFlow, tx: &TimedFlow) -> Result<Vec<Value>, &'static str> {
    if rx.base.port != tx.base.port || tx.base.fault != 0 || tx.base.raced != 0 || tx.base.busy != 0
    {
        return Err("uncertain_stream");
    }
    match tx.withheld {
        0 => (),
        1 => return Err("request_not_isolated"),
        2 => return Err("unsupported_command"),
        3 => return Err("sample_limit"),
        _ => return Err("uncertain_stream"),
    }
    let n = rx.base.count as usize;
    if n > rx.times.len() || tx.base.count as usize > tx.times.len() {
        return Err("sample_limit");
    }
    if n != tx.base.count as usize || n == 0 {
        return Err("unmatched_frames");
    }
    // Calls to the parser clock can straddle a request on another CPU.
    // Completions in the same payload still arrived together, not serially.
    if rx.base.max_batch > 1 {
        return Err("overlap_or_order");
    }
    (0..n)
        .map(|i| {
            let (start, end) = (tx.times[i], rx.times[i]);
            if start == 0 || end < start || (i > 0 && start <= rx.times[i - 1]) {
                return Err("overlap_or_order");
            }
            let command = match tx.base.items[i] {
                1 => "GET",
                2 => "AUTH",
                3 => "PING",
                4 => "BLPOP",
                5 => "BRPOP",
                _ => return Err("unsupported_command"),
            };
            if !Reply::unpack(rx.base.items[i]).is_some_and(|reply| reply.accepts(command)) {
                return Err("unexpected_reply");
            }
            Ok(json!({"reply_index":i,"command":command,"elapsed_ns":end-start}))
        })
        .collect()
}

fn unavailable(reason: &str) -> Value {
    json!({"status":"unavailable","reason":reason})
}

fn pair(cookie: u64, rx: Option<TimedFlow>, tx: Option<TimedFlow>) -> (Value, bool) {
    let Some(rx) = rx else {
        return (
            json!({"socket_cookie":cookie.to_string(),"local_port":tx.map(|r| r.base.port),
            "outcome":"missing_server_anchor","replies":[],"timing":unavailable("missing_anchor")}),
            true,
        );
    };
    let samples = tx
        .as_ref()
        .ok_or("missing_anchor")
        .and_then(|tx| correlate(&rx, tx));
    let (mut row, partial) = render(cookie, rx.base);
    row["timing"] = if partial {
        unavailable("uncertain_stream")
    } else {
        match samples {
            Ok(v) => json!({"status":"measured","samples":v}),
            Err(reason) => unavailable(reason),
        }
    };
    (
        row,
        partial
            || tx
                .as_ref()
                .is_none_or(|r| r.base.fault != 0 || r.base.raced != 0 || r.base.busy != 0),
    )
}

pub fn observe_redis_resp_timed(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: "redis_resp2_request_timing",
        code: concat!(
            "#define REDIS_TIMING 1\n",
            include_str!("../../../../ebpf/production/redis_resp.bpf.c")
        ),
        headers: HEADERS,
        port_define: "REDIS_PORT",
        program: c"redis_resp_in",
        rows: c"flows",
    };
    let egress = tcp_observer::ClientEgress {
        program: c"redis_resp_out",
        rows: c"client_flows",
        render_pair: |k, s, c, _| pair(k, s, c),
    };
    // SAFETY: Both maps have u64 cookie keys and the same integer-only TimedFlow ABI.
    let (mut report, partial) = unsafe {
        tcp_observer::observe_scoped(
            spec,
            (path, port, seconds),
            stop,
            ready,
            |key, rx| pair(key, Some(rx), None),
            Some(egress),
        )
    }?;
    suppress_on_loss(&mut report);
    Ok((report, partial))
}

fn suppress_on_loss(report: &mut Value) {
    // Packet-level losses without an attributable cookie invalidate timing across this capture.
    if report["counters"]
        .as_object()
        .is_none_or(|c| c.values().any(|n| n.as_u64() != Some(0)))
        && let Some(rows) = report["connections"].as_array_mut()
    {
        for row in rows {
            row["timing"] = unavailable("capture_loss");
        }
    }
}

#[cfg(test)]
mod offline;

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> (TimedFlow, TimedFlow) {
        let mut tx = TimedFlow::default();
        let mut rx = TimedFlow::default();
        rx.base.port = 53107;
        tx.base.port = rx.base.port;
        rx.base.segments = 2;
        rx.base.max_batch = 1;
        tx.base.count = 2;
        rx.base.count = 2;
        tx.base.items[..2].copy_from_slice(&[1, 3]);
        rx.base.items[..2].copy_from_slice(&[5, 1]);
        tx.times[..2].copy_from_slice(&[10, 30]);
        rx.times[..2].copy_from_slice(&[20, 40]);
        (rx, tx)
    }

    #[test]
    fn separate_clock_reads_do_not_turn_a_reply_batch_into_serial_exchanges() {
        let (mut rx, tx) = two();
        rx.base.max_batch = 2;
        rx.base.segments = 1;
        let report = tcp_observer::synthetic_report(
            "redis_resp2_request_timing",
            "ipv4_loopback_client_bidirectional",
            pair(7, Some(rx), Some(tx)),
        );
        let result = crate::evidence::redis::diagnose(&report.to_string()).unwrap();
        assert!(!result.incomplete);
        assert_eq!(result.batched_connection_indexes, [0]);
        let summary = result.timing_summary.unwrap();
        assert_eq!(summary.unavailable_by_reason["overlap_or_order"], 1);
        assert_eq!(summary.elapsed_ns.samples, 0);
        assert_eq!(summary.uncorrelated_replies, 2);
    }

    #[test]
    fn never_expose_a_prefix_or_overlapping_sample() {
        for (kind, reason) in [
            "unmatched_frames",
            "overlap_or_order",
            "unexpected_reply",
            "uncertain_stream",
            "missing_anchor",
        ]
        .into_iter()
        .enumerate()
        {
            let (mut rx, mut tx) = two();
            match kind {
                0 => rx.base.count -= 1,
                1 => tx.times[1] = rx.times[0],
                2 => rx.base.items[1] = 7,
                3 => rx.base.state = 1,
                _ => (),
            }
            let (row, incomplete) = pair(7, Some(rx), (kind != 4).then_some(tx));
            assert_eq!(row["timing"], unavailable(reason));
            assert_eq!(incomplete, kind >= 3);
            let report = tcp_observer::synthetic_report(
                "redis_resp2_request_timing",
                "ipv4_loopback_client_bidirectional",
                (row, incomplete),
            );
            let result = crate::evidence::redis::diagnose(&report.to_string()).unwrap();
            let summary = result.timing_summary.unwrap();
            assert_eq!(summary.elapsed_ns.samples, 0);
            assert_eq!(summary.unavailable_by_reason[reason], 1);
            assert_eq!(summary.uncorrelated_replies, result.replies.top_level);
        }
    }
}
