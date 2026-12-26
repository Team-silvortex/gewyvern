use super::*;
use crate::live_capture::mysql::event;
use serde_json::Value;
use std::sync::atomic::AtomicBool;

#[derive(Default)]
#[repr(C)]
struct Flow {
    busy: u64,
    raced: u64,
    origin: u32,
    next: u32,
    port: u32,
    fault: u32,
    phase: u32,
    expected: u32,
    header: u32,
    length: u32,
    pos: u32,
    skip: u32,
    kind: u32,
    number: u32,
    mask: u32,
    width: u32,
    count: u32,
    closed: u32,
    segments: u32,
    max_batch: u32,
    items: [u32; 32],
}
const _: () = assert!(size_of::<Flow>() == 216);

fn render(cookie: u64, row: Flow) -> (Value, bool) {
    tcp_observer::EventStream {
        conflicting: row.busy != 0 || row.raced != 0,
        partial: row.header != 0 || !matches!(row.phase, 2 | 6),
        port: row.port,
        fault: row.fault,
        segments: row.segments,
        count: row.count,
        items: &row.items,
    }
    .render(cookie, event)
}
pub fn observe_mysql(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: "mysql_classic_single_column",
        code: include_str!("../../../ebpf/production/mysql.bpf.c"),
        headers: tcp_observer::STREAM_HEADERS,
        port_define: "MYSQL_PORT",
        program: c"mysql_classic_in",
        rows: c"flows",
    };
    // SAFETY: Flow matches struct my_flow, keyed by u64 socket cookies.
    unsafe { tcp_observer::observe(spec, (path, port, seconds), stop, ready, render) }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn native_report_roundtrips_and_hides_prefixes_on_incomplete_sockets() {
        use crate::evidence::mysql::diagnose;
        use crate::live_capture::mysql::memory::{BACKEND, traces};
        let expected: Value = serde_json::from_str(BACKEND).unwrap();
        for (i, trace) in traces().iter().enumerate() {
            let mut flow = Flow {
                phase: trace.phase,
                fault: trace.fault,
                port: 49321 + i as u32,
                count: trace.items.len() as u32,
                segments: trace.segments,
                ..Flow::default()
            };
            flow.items[..trace.items.len()].copy_from_slice(&trace.items);
            let report = tcp_observer::synthetic_report(
                "mysql_classic_single_column",
                "ipv4_loopback_client_ingress",
                render(8170401 + i as u64, flow),
            );
            let result = diagnose(&report.to_string()).unwrap();
            assert!(result.exchange_summary.is_none());
            if i < 2 {
                assert_eq!(report["connections"][0], expected["connections"][i]);
                assert_eq!(result.incomplete, Some(false));
            } else {
                assert_eq!(result.incomplete, Some(true));
                assert_eq!(result.totals.events, 0);
                assert_eq!(result.gap_connection_indexes, [0]);
                assert_eq!(
                    result.observations[0].outcome,
                    if i == 2 {
                        "unsupported_type"
                    } else {
                        "partial_frame"
                    }
                );
            }
        }
    }

    #[test]
    fn unfinished_result_or_auth_exchange_withholds_past_events() {
        for phase in [0, 1, 3, 4, 5] {
            let mut row = Flow {
                phase,
                count: 1,
                ..Flow::default()
            };
            row.items[0] = 1 << 24;
            let (report, incomplete) = render(3, row);
            assert!(incomplete);
            assert_eq!(report["events"], json!([]));
        }
        assert_ne!(event(6 << 24), event(7 << 24));
        assert_eq!(event(5 << 24 | 3 << 16 | 1064), None);
    }
}
