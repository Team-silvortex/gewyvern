use super::*;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

mod timing;
pub use timing::observe_http_request_timing;

#[derive(Default)]
#[repr(C)]
struct Flow<T> {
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
    framing: u32,
    left: u32,
    metadata_bytes: u32,
    decoded: u32,
    frames: T,
}
type Responses = Flow<[u32; 32]>;
const _: () = assert!(size_of::<Responses>() == 208);
const UNTIL_FIN: u32 = 4;

fn incomplete(outcome: &str) -> bool {
    !matches!(outcome, "framed" | "close_delimited")
}

impl<T> Flow<T> {
    fn fault(&self) -> Option<&'static str> {
        Some(match self.fault {
            _ if self.busy != 0 || self.raced != 0 => "conflicting",
            0 => return None,
            1 => "sequence_discontinuity",
            2 => "malformed_frame",
            3 => "unsupported_framing",
            4 => "limit_reached",
            5 => "segment_budget_exhausted",
            6 => "read_failure",
            7 => "unmatched_response",
            _ => "invalid_map_record",
        })
    }

    fn partial(&self) -> bool {
        self.state != 0 || self.metadata_bytes != 0
    }

    // Only the ingress map can release a staged response. The TCP observer
    // checks the FIN sequence, including payload on the FIN segment, first.
    fn response_tail(&self, codes: &[u32]) -> Result<bool, &'static str> {
        if let Some(fault) = self.fault() {
            return Err(fault);
        }
        if self.framing != UNTIL_FIN {
            return Ok(false);
        }
        if codes.get(self.count as usize) != Some(&self.status)
            || !(200..=599).contains(&self.status)
            || matches!(self.status, 204 | 304)
        {
            return Err("invalid_map_record");
        }
        match self.closed {
            1 => Ok(true),
            0 => Err("awaiting_eof"),
            4 | 5 => Err("reset_before_eof"),
            _ => Err("invalid_map_record"),
        }
    }
}

impl Responses {
    fn classify(&self) -> (&'static str, &[u32]) {
        // A race or discontinuity may concern already observed bytes. Other
        // faults stop at the current response and leave a verified prefix.
        let tail = self.response_tail(&self.frames);
        let count = self.count.saturating_add(u32::from(tail == Ok(true)));
        let Some(codes) = self
            .frames
            .get(..count as usize)
            .filter(|codes| codes.iter().all(|c| (100..=599).contains(c) && *c != 101))
        else {
            return ("invalid_map_record", &[]);
        };
        let outcome = match tail {
            Err(why @ ("conflicting" | "sequence_discontinuity" | "invalid_map_record")) => {
                return (why, &[]);
            }
            Err(why) => why,
            Ok(true) => "close_delimited",
            Ok(false) if codes.is_empty() || self.partial() => "partial_response",
            Ok(false) if codes.last().is_some_and(|&c| c < 200) => "awaiting_final",
            Ok(false) => "framed",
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
                    incomplete(outcome),
                )
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_in_order_fin_releases_the_staged_status() {
        let mut row = Responses {
            count: 1,
            framing: UNTIL_FIN,
            status: 503,
            ..Default::default()
        };
        row.frames[..2].copy_from_slice(&[204, 503]);
        assert_eq!(row.classify(), ("awaiting_eof", &[204][..]));
        for flags in [4, 5] {
            row.closed = flags;
            assert_eq!(row.classify(), ("reset_before_eof", &[204][..]));
        }
        row.closed = 1;
        assert_eq!(row.classify(), ("close_delimited", &[204, 503][..]));
        row.fault = 4;
        assert_eq!(row.classify(), ("limit_reached", &[204][..]));
        row.fault = 1;
        assert_eq!(row.classify(), ("sequence_discontinuity", &[][..]));
        row.fault = 0;
        row.frames[1] = 200;
        assert_eq!(row.classify(), ("invalid_map_record", &[][..]));
    }

    #[test]
    fn completed_codes_survive_a_partial_tail_but_not_ambiguous_streams() {
        let mut row = Responses::default();
        assert_eq!(row.classify(), ("partial_response", &[][..]));
        row.frames[..2].copy_from_slice(&[103, 503]);
        row.count = 1;
        assert_eq!(row.classify(), ("awaiting_final", &[103][..]));
        row.count = 2;
        assert_eq!(row.classify(), ("framed", &[103, 503][..]));
        row.metadata_bytes = 1;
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
            frames: [200; 32],
            ..Default::default()
        };
        assert_eq!(row.classify(), ("invalid_map_record", &[][..]));
        row.count = 32;
        assert_eq!(row.classify(), ("framed", &[200; 32][..]));
        for code in [99, 101, 600] {
            row.frames[31] = code;
            assert_eq!(row.classify(), ("invalid_map_record", &[][..]));
        }
    }
}
