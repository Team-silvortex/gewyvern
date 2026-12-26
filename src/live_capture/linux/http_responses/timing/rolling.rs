use super::*;

mod lifetime;
#[cfg(test)]
mod profile;
use lifetime::{History, Lifetime, StatusClass};

#[repr(C)]
#[derive(Default)]
struct Ring {
    flow: Timed,
    retired: u32,
    // Request side: sequence after the last retired request. Response side:
    // number of retired finals (retired also includes interim frames).
    boundary: u32,
    previous_end_ns: u64,
    history: [History; 7],
    classes: [StatusClass; 2],
}
const _: () = assert!(size_of::<Ring>() == 5960);

impl Ring {
    fn take_ordered_flow(&mut self) -> Timed {
        let head = self.retired as usize % CAP;
        let f = &mut self.flow.frames;
        // Rotate the partial slot as well: the parser can stop mid-upload,
        // in final headers or on a response delimited only by FIN.
        f.codes.rotate_left(head);
        f.first_ns.rotate_left(head);
        f.headers_ns.rotate_left(head);
        f.end_ns.rotate_left(head);
        f.edges.rotate_left(head);
        f.headers.rotate_left(head);
        std::mem::take(&mut self.flow)
    }
}

fn render(
    lifetime: &mut Lifetime,
    cookie: u64,
    server: Option<Ring>,
    client: Option<Ring>,
    window: tcp_observer::CaptureWindow,
) -> (Value, bool) {
    let (mut s, mut c) = match (server, client) {
        (Some(s), Some(c)) => (s, c),
        (s, c) => return pair(cookie, s.map(|r| r.flow), c.map(|r| r.flow), window),
    };
    let retired = c.retired;
    let previous = s.previous_end_ns;
    let base = c.boundary;
    if retired != s.boundary
        || s.retired < retired
        || u64::from(s.retired) > u64::from(retired) * CAP as u64
        || (retired == 0) != (previous == 0)
        || !lifetime::valid(&c, &s)
    {
        return (
            json!({"socket_cookie":cookie.to_string(), "local_port":c.flow.port,
            "outcome":"invalid_map_record", "transactions":[]}),
            true,
        );
    }
    let mut client = c.take_ordered_flow();
    let server = s.take_ordered_flow();
    if retired != 0 {
        client.origin = base;
    }
    let first = client.frames.first_ns[0];
    let mut accepted = false;
    let (mut row, partial) = pair_with(
        cookie,
        Some(server),
        Some(client),
        window,
        |outcome, txs| {
            if matches!(
                outcome,
                "conflicting" | "invalid_map_record" | "sequence_discontinuity"
            ) {
                return;
            }
            if retired != 0
                && let Some(tx) = txs.first_mut()
            {
                tx.reuse_idle_ns = first.checked_sub(previous);
            }
            lifetime.merge(cookie, &c, &s, txs);
            accepted = true;
        },
    );
    if accepted {
        row["first_transaction_index"] = json!(retired);
    }
    (row, partial)
}

/// Retain the newest bounded window instead of stopping after the first eight frames.
pub fn observe_http_rolling_timing(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = timing_spec(concat!(
        "#define HTTP_ROLLING\n",
        include_str!("../../../../../ebpf/production/http_timing.bpf.c")
    ));
    let mut lifetime = Lifetime::default();
    let extra = tcp_observer::ClientEgress {
        program: c"http_timed_out",
        rows: c"client_flows",
        render_pair: |cookie, s, c, window| render(&mut lifetime, cookie, s, c, window),
    };
    // SAFETY: Both HTTP_ROLLING maps use the integer-only Ring layout.
    let (mut report, incomplete) = unsafe {
        tcp_observer::observe_scoped(
            spec,
            (path, port, seconds),
            stop,
            ready,
            |k, s: Ring| pair(k, Some(s.flow), None, None),
            Some(extra),
        )
    }?;
    report["timing_window"] = json!({"mode":"rolling", "frames_per_direction":CAP});
    report["lifetime_summary"] = lifetime.report();
    Ok((report, incomplete))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ten retired requests and 15 retired response frames put the rings at
    // different offsets. Both the response slots and TCP sequences wrap.
    pub(super) fn rings() -> (Ring, Ring) {
        let mut c = Ring {
            retired: 10,
            boundary: u32::MAX - 9,
            ..Ring::default()
        };
        c.flow.origin = 900;
        c.flow.count = 1;
        c.flow.next = 8;
        let req = &mut c.flow.frames;
        req.codes[2] = 4;
        req.headers[2] = u32::MAX;
        req.edges[2] = 8;
        req.first_ns[2] = 100;
        req.headers_ns[2] = 110;
        req.end_ns[2] = 130;
        let mut s = Ring {
            retired: 15,
            boundary: 10,
            previous_end_ns: 90,
            ..Ring::default()
        };
        s.flow.count = 2;
        let res = &mut s.flow.frames;
        res.finals = 1;
        for (i, code, ack, at) in [(7, 100, u32::MAX, 120), (0, 204, 8, 150)] {
            res.codes[i] = code;
            res.edges[i] = ack;
            res.first_ns[i] = at;
            res.headers_ns[i] = at + 2;
            res.end_ns[i] = at + 2;
        }
        c.history[0] = History::example(10, 1000);
        c.classes[0].total = History::example(10, 1000);
        c.classes[0].counts[4] = 10;
        s.history = std::array::from_fn(|i| {
            History::example(if i == 5 { 9 } else { 10 }, if i == 6 { 1000 } else { 200 })
        });
        (s, c)
    }

    #[test]
    fn offline_evidence_ranks_rendered_rolling_samples_not_lifetime_histograms() {
        for fault in [false, true] {
            let (mut s, mut c) = rings();
            c.flow.port = 43210;
            s.flow.port = c.flow.port;
            if fault {
                s.boundary -= 1;
            }
            let mut lifetime = Lifetime::default();
            let rendered = render(&mut lifetime, 91, Some(s), Some(c), None);
            let mut raw = tcp_observer::synthetic_report(
                timing_spec("").kind,
                "ipv4_loopback_client_bidirectional",
                rendered,
            );
            raw["timing_window"] = json!({"mode":"rolling", "frames_per_direction":CAP});
            raw["lifetime_summary"] = lifetime.report();
            raw["timing_summary"] = crate::http::timing::summarize(&raw);
            let saved = crate::evidence::http::diagnose(&raw.to_string()).unwrap();
            assert_eq!(saved.incomplete, fault);
            let summary = saved.timing_summary.unwrap();
            assert_eq!(
                summary["rolling_window"],
                raw["timing_summary"]["rolling_window"]
            );
            assert_eq!(summary["completed_requests"], if fault { 0 } else { 1 });
            if fault {
                assert!(summary["metrics"]["total_ns"]["slowest"].is_null());
            } else {
                let slow = &summary["metrics"]["total_ns"]["slowest"];
                assert_eq!(slow["duration_ns"], 52);
                assert_eq!(slow["socket_transaction_index"], 10);
                assert_eq!(
                    raw["lifetime_summary"]["metrics"]["total_ns"]["slowest"]["duration_ns"],
                    1000
                );
            }
        }
    }

    #[test]
    fn window_rebases_sequences_and_carries_idle_only_across_nonoverlapping_pairs() {
        for (previous, idle) in [(90, json!(10)), (105, Value::Null)] {
            let (mut s, c) = rings();
            s.previous_end_ns = previous;
            let mut lifetime = Lifetime::default();
            let (row, partial) = render(&mut lifetime, 1, Some(s), Some(c), None);
            assert!(!partial);
            let report = lifetime.report();
            assert_eq!(report["completed_requests"], 11);
            assert_eq!(report["by_method"]["GET"]["completed_requests"], 10);
            assert_eq!(
                report["by_method"]["POST"]["total_ns"]["slowest"]["socket_transaction_index"],
                10
            );
            assert_eq!(
                report["metrics"]["total_ns"]["slowest"]["duration_ns"],
                1000
            );
            assert_eq!(
                report["metrics"]["reuse_idle_ns"]["samples"],
                9 + u64::from(previous <= 100)
            );
            assert_eq!(row["first_transaction_index"], 10);
            assert_eq!(
                row["transactions"],
                json!([{
                    "method":"POST","interim_statuses":[100],"status":204,"reuse_idle_ns":idle,
                    "request_headers_ns":10,"request_body_ns":20,"final_ttfb_ns":20,
                    "response_headers_ns":2,"response_body_ns":0
                }])
            );
        }
    }

    #[test]
    fn inconsistent_or_discontinuous_rings_do_not_claim_evicted_samples() {
        for fault in [
            "invalid_map_record",
            "sequence_discontinuity",
            "conflicting",
        ] {
            let (mut s, c) = rings();
            match fault {
                "invalid_map_record" => s.boundary -= 1,
                "sequence_discontinuity" => s.flow.fault = 1,
                _ => s.flow.raced = 1,
            }
            let mut lifetime = Lifetime::default();
            let (row, partial) = render(&mut lifetime, 1, Some(s), Some(c), None);
            assert!(partial);
            assert_eq!(lifetime.report()["completed_requests"], 0);
            assert_eq!(row["outcome"], fault);
            assert_eq!(row["transactions"], json!([]));
            assert!(row.get("first_transaction_index").is_none());
        }
    }
}
