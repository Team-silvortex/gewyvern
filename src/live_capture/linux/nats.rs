use super::*;
use serde_json::{Value, json};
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
    state: u32,
    greeted: u32,
    parser: [u32; 10],
    count: u32,
    closed: u32,
    segments: u32,
    max_batch: u32,
    items: [u32; 32],
}
const _: () = assert!(size_of::<Flow>() == 224);

fn render(cookie: u64, row: Flow) -> (Value, bool) {
    tcp_observer::EventStream {
        conflicting: row.busy != 0 || row.raced != 0,
        partial: row.state != 0 || row.greeted != 1,
        fault: row.fault,
        port: row.port,
        segments: row.segments,
        count: row.count,
        items: &row.items,
    }
    .render(cookie, |n| {
        (n <= 1024 * 1024).then(|| json!({"type":"message","payload_bytes":n}))
    })
}

pub fn observe_nats(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: "nats_core_messages",
        code: include_str!("../../../ebpf/production/nats.bpf.c"),
        headers: tcp_observer::STREAM_HEADERS,
        port_define: "NATS_PORT",
        program: c"nats_core_in",
        rows: c"flows",
    };
    // SAFETY: Flow mirrors nats_flow, keyed by u64 socket cookies.
    unsafe { tcp_observer::observe(spec, (path, port, seconds), stop, ready, render) }
}
