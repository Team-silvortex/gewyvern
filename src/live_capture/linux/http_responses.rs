use super::*;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[derive(Default)]
#[repr(C)]
struct Responses {
    busy: u64,
    raced: u64,
    origin: u32,
    next: u32,
    port: u32,
    fault: u32,
    count: u32,
    closed: u32,
    segments: u32,
    max_batch: u32,
    state: u32,
    pos: u32,
    status: u32,
    candidates: u32,
    has_length: u32,
    left: u32,
    header_bytes: u32,
    reserved: u32,
    statuses: [u32; 32],
}
const _: () = assert!(size_of::<Responses>() == 208);

impl Responses {
    fn classify(&self) -> (&'static str, &[u32]) {
        // A race or discontinuity may concern already observed bytes. Other
        // faults stop at the current response and leave a verified prefix.
        if self.busy != 0 || self.raced != 0 {
            return ("conflicting", &[]);
        }
        let Some(codes) = self
            .statuses
            .get(..self.count as usize)
            .filter(|codes| codes.iter().all(|c| (100..=599).contains(c) && *c != 101))
        else {
            return ("invalid_map_record", &[]);
        };
        let outcome = match self.fault {
            0 if codes.is_empty() || self.state != 0 || self.header_bytes != 0 => {
                "partial_response"
            }
            0 if codes.last().is_some_and(|&c| c < 200) => "awaiting_final",
            0 => "framed",
            1 => return ("sequence_discontinuity", &[]),
            2 => "malformed_frame",
            3 => "unsupported_framing",
            4 => "limit_reached",
            5 => "segment_budget_exhausted",
            6 => "read_failure",
            _ => return ("invalid_map_record", &[]),
        };
        (outcome, codes)
    }
}

/// Ordered, bounded HTTP/1.1 ingress for clients that do not use HEAD or CONNECT.
pub fn observe_http_response_sequence(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: "http11_response_sequence",
        code: include_str!("../../../ebpf/production/http_responses.bpf.c"),
        headers: tcp_observer::STREAM_HEADERS,
        port_define: "HTTP_PORT",
        program: c"http_seq_in",
        rows: c"flows",
    };
    // SAFETY: Responses matches struct http_flow and the shared u64-keyed stream map.
    unsafe {
        tcp_observer::observe(
            spec,
            (path, port, seconds),
            stop,
            ready,
            |cookie, row: Responses| {
                let (outcome, statuses) = row.classify();
                (
                    json!({
                        "socket_cookie":cookie.to_string(), "local_port":row.port, "outcome":outcome,
                        "statuses":statuses, "server_payload_segments":row.segments
                    }),
                    outcome != "framed",
                )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_codes_survive_a_partial_tail_but_not_ambiguous_streams() {
        let mut row = Responses::default();
        assert_eq!(row.classify(), ("partial_response", &[][..]));
        row.statuses[..2].copy_from_slice(&[103, 503]);
        row.count = 1;
        assert_eq!(row.classify(), ("awaiting_final", &[103][..]));
        row.count = 2;
        assert_eq!(row.classify(), ("framed", &[103, 503][..]));
        row.header_bytes = 1;
        assert_eq!(row.classify(), ("partial_response", &[103, 503][..]));
        row.fault = 3;
        assert_eq!(row.classify(), ("unsupported_framing", &[103, 503][..]));
        row.fault = 1;
        assert_eq!(row.classify(), ("sequence_discontinuity", &[][..]));
        row.raced = 1;
        assert_eq!(row.classify(), ("conflicting", &[][..]));
    }

    #[test]
    fn invalid_map_counts_and_codes_cannot_be_exported() {
        let mut row = Responses {
            count: 33,
            statuses: [200; 32],
            ..Default::default()
        };
        assert_eq!(row.classify(), ("invalid_map_record", &[][..]));
        row.count = 32;
        assert_eq!(row.classify(), ("framed", &[200; 32][..]));
        for code in [99, 101, 600] {
            row.statuses[31] = code;
            assert_eq!(row.classify(), ("invalid_map_record", &[][..]));
        }
    }
}
