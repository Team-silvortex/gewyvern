use super::*;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

mod timing;
pub use timing::{observe_http_request_timing, observe_http_rolling_timing};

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
const CL: u32 = 1;
const CHUNKED: u32 = 2;
const TRAILERS: u32 = 3;
const UNTIL_FIN: u32 = 4;
const BODY: u32 = 10;
const MAX_BODY: u32 = 16 * 1024 * 1024;
const SEQUENCE_KIND: &str = "http11_response_sequence";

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

    // A size in progress is not declared data. Only BODY has a byte debt;
    // chunk boundaries, extensions and trailers never count toward payload.
    fn framed_body_progress(&self) -> Option<Value> {
        if self.fault().is_some() || self.decoded > MAX_BODY {
            return None;
        }
        match (self.framing, self.state) {
            (CL, BODY) if self.left > 0 => Some(json!({
                "framing":"content_length", "phase":"data",
                "observed_bytes":self.decoded.checked_sub(self.left)?,
                "remaining_bytes":self.left
            })),
            (CHUNKED, BODY) if self.left > 0 => Some(json!({
                "framing":"chunked", "phase":"data",
                "observed_bytes":self.decoded.checked_sub(self.left)?,
                "chunk_remaining_bytes":self.left
            })),
            (CHUNKED | TRAILERS, state) => {
                let phase = match (self.framing, state) {
                    (CHUNKED, 11..=12 | 15..=23) => "chunk_size",
                    (CHUNKED, 13..=14) => "chunk_delimiter",
                    (TRAILERS, _) => "trailers",
                    _ => return None,
                };
                Some(json!({"framing":"chunked", "phase":phase, "observed_bytes":self.decoded}))
            }
            _ => None,
        }
    }

    fn body_progress(&self, outcome: &str) -> Option<Value> {
        match outcome {
            "partial_response" => self.framed_body_progress(),
            "awaiting_eof" | "reset_before_eof"
                if self.framing == UNTIL_FIN
                    && self.state == BODY
                    && self.fault().is_none()
                    && self.decoded <= MAX_BODY =>
            {
                Some(json!({
                    "framing":"close_delimited", "phase":"awaiting_fin", "observed_bytes":self.decoded
                }))
            }
            _ => None,
        }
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

fn render_sequence(cookie: u64, row: Responses) -> (Value, bool) {
    let (outcome, statuses) = row.classify();
    let mut value = json!({
        "socket_cookie":cookie.to_string(), "local_port":row.port, "outcome":outcome,
        "statuses":statuses, "server_payload_segments":row.segments
    });
    if let Some(progress) = row.body_progress(outcome) {
        value["body_progress"] = progress;
    }
    (value, incomplete(outcome))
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
        kind: SEQUENCE_KIND,
        code: include_str!("../../../ebpf/production/http_responses.bpf.c"),
        headers: tcp_observer::STREAM_HEADERS,
        port_define: "HTTP_PORT",
        program: c"http_seq_in",
        rows: c"flows",
    };
    // SAFETY: Responses matches struct http_flow and the shared u64-keyed stream map.
    unsafe { tcp_observer::observe(spec, (path, port, seconds), stop, ready, render_sequence) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_evidence_does_not_release_staged_sequence_status_before_fin() {
        for (closed, outcome, finals) in [
            (0, "awaiting_eof", 1),
            (4, "reset_before_eof", 1),
            (1, "close_delimited", 2),
        ] {
            let mut row = Responses {
                port: 43210,
                count: 2,
                segments: 4,
                closed,
                framing: UNTIL_FIN,
                state: BODY,
                status: 503,
                decoded: 27,
                ..Default::default()
            };
            row.frames[..3].copy_from_slice(&[103, 200, 503]);
            let raw = tcp_observer::synthetic_report(
                SEQUENCE_KIND,
                "ipv4_loopback_client_ingress",
                render_sequence(9, row),
            );
            let saved = crate::evidence::http::diagnose(&raw.to_string()).unwrap();
            assert_eq!(saved.observations[0]["outcome"], outcome);
            assert_eq!(saved.interim_responses, 1);
            assert_eq!(saved.final_responses, finals);
            assert_eq!(saved.by_status.contains_key(&503), closed == 1);
            assert!(saved.timing_summary.is_none());
        }
    }

    #[test]
    fn partial_bodies_count_only_declared_data_not_the_next_size_or_trailer() {
        let mut row = Responses {
            framing: CL,
            state: 10,
            left: 3,
            decoded: 10,
            ..Default::default()
        };
        assert_eq!(
            row.body_progress("partial_response").unwrap(),
            json!({
                "framing":"content_length","phase":"data","observed_bytes":7,"remaining_bytes":3
            })
        );
        row.framing = CHUNKED;
        assert_eq!(
            row.body_progress("partial_response").unwrap(),
            json!({
                "framing":"chunked","phase":"data","observed_bytes":7,"chunk_remaining_bytes":3
            })
        );
        row.left = 12;
        assert!(row.body_progress("partial_response").is_none());
        for (framing, state, phase) in [
            (CHUNKED, 11, "chunk_size"),
            (CHUNKED, 20, "chunk_size"),
            (CHUNKED, 14, "chunk_delimiter"),
            (TRAILERS, 4, "trailers"),
        ] {
            row.state = state;
            row.framing = framing;
            assert_eq!(
                row.body_progress("partial_response").unwrap(),
                json!({"framing":"chunked","phase":phase,"observed_bytes":10})
            );
        }
        row.framing = CL;
        row.state = 6;
        assert!(row.body_progress("partial_response").is_none());
        row.state = 10;
        row.left = 1;
        assert!(row.body_progress("framed").is_none());
        row.raced = 1;
        assert!(row.body_progress("partial_response").is_none());
    }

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
