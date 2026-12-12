use super::*;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Item {
    id: u16,
    length: u16,
    flags: u32,
    question: u32,
}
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
    parser: [u32; 7],
    count: u32,
    closed: u32,
    segments: u32,
    max_batch: u32,
    items: [Item; 24],
}
const _: () = assert!(size_of::<Flow>() == 368);

fn direction(cookie: u64, row: Flow) -> (Value, bool) {
    let (mut report, incomplete) = tcp_observer::EventStream {
        conflicting: row.busy != 0 || row.raced != 0, partial: row.state != 0, fault: row.fault,
        port: row.port, segments: row.segments, count: row.count, items: &row.items,
    }.render(cookie, |i| {
        (i.length >= 17 && i.flags & !0x10f == 0).then(||
            json!({"message_id":i.id,"message_bytes":i.length,"tc":i.flags&256!=0,"header_rcode":i.flags&15,
                "question_type":i.question >> 16,"question_class":i.question & 0xffff}))
    });
    (
        json!({"outcome":report["outcome"],"frames":report["events"].take()}),
        incomplete,
    )
}

fn pair(cookie: u64, server: Option<Flow>, client: Option<Flow>) -> (Value, bool) {
    let port = client.as_ref().or(server.as_ref()).map(|r| r.port);
    let side = |row: Option<Flow>| match row {
        Some(r) if Some(r.port) == port => direction(cookie, r),
        Some(_) => (json!({"outcome":"conflicting","frames":[]}), true),
        None => (json!({"outcome":"not_observed","frames":[]}), true),
    };
    let (queries, qi) = side(client);
    let (responses, ri) = side(server);
    (
        json!({"socket_cookie":cookie.to_string(),"local_port":port,"queries":queries,"responses":responses}),
        qi || ri,
    )
}

pub fn observe_dns_tcp(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: "dns_tcp_frames",
        code: include_str!("../../../ebpf/production/dns_tcp.bpf.c"),
        headers: tcp_observer::STREAM_HEADERS,
        port_define: "DNS_TCP_PORT",
        program: c"dns_tcp_in",
        rows: c"flows",
    };
    let extra = tcp_observer::ClientEgress {
        program: c"dns_tcp_out",
        rows: c"client_flows",
        render_pair: |k, s, c, _| pair(k, s, c),
    };
    // SAFETY: Both maps use socket cookie keys and the integer-only dns_flow layout.
    unsafe {
        tcp_observer::observe_scoped(
            spec,
            (path, port, seconds),
            stop,
            ready,
            direction,
            Some(extra),
        )
    }
}
