use super::*;
use crate::live_capture::smtp_dialog::{Line, analyze};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[repr(C)]
#[derive(Default)]
struct Flow {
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
    len: u32,
    cr: u32,
    mask: u32,
    dot: u32,
    code: u32,
    more: u32,
    multi: u32,
    ack: u32,
    items: [Line; 20],
}
const _: () = assert!(size_of::<Flow>() == 320);

impl Flow {
    fn lines(&self) -> Result<&[Line], &'static str> {
        if self.busy != 0 || self.raced != 0 {
            return Err("conflicting");
        }
        match self.fault {
            0 => {}
            1 => return Err("sequence_discontinuity"),
            2 => return Err("malformed_line"),
            4 => return Err("limit_reached"),
            5 => return Err("segment_budget_exhausted"),
            _ => return Err("read_failure"),
        }
        if self.len != 0 || self.cr != 0 || self.multi != 0 {
            return Err("partial_line");
        }
        self.items
            .get(..self.count as usize)
            .ok_or("invalid_map_record")
    }
}

fn pair(cookie: u64, server: Option<Flow>, client: Option<Flow>) -> (Value, bool) {
    let port = server.as_ref().or(client.as_ref()).map(|r| r.port);
    let result = || {
        let (s, c) = (
            server.as_ref().ok_or("missing_direction")?,
            client.as_ref().ok_or("missing_direction")?,
        );
        if s.port != c.port {
            return Err("conflicting");
        }
        Ok(analyze(c.origin, c.lines()?, s.lines()?))
    };
    let (outcome, events) = result().unwrap_or_else(|why| (why, vec![]));
    (
        json!({"socket_cookie":cookie.to_string(),"local_port":port,"outcome":outcome,"events":events}),
        outcome != "framed",
    )
}

pub fn observe_smtp(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: "smtp_data_turns",
        code: include_str!("../../../ebpf/production/smtp.bpf.c"),
        headers: tcp_observer::STREAM_HEADERS,
        port_define: "SMTP_PORT",
        program: c"smtp_in",
        rows: c"flows",
    };
    let extra = tcp_observer::ClientEgress {
        program: c"smtp_out",
        rows: c"client_flows",
        render_pair: |k, s, c, _| pair(k, s, c),
    };
    // SAFETY: Both maps use socket cookie keys and integer-only smtp_flow values.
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
