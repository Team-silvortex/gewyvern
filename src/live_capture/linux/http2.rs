use super::*;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Item {
    stream: u32,
    detail: u32,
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
    length: u32,
    stream: u32,
    last: u32,
    error: u32,
    left: u16,
    pos: u8,
    block_result: u8,
    kind: u8,
    flags: u8,
    preface: u8,
    magic: u8,
    count: u32,
    segments: u32,
    closed: u16,
    max_batch: u16,
    block_stream: u32,
    continued: u32,
    padded_headers: u32,
    padded_data: u32,
    priority_headers: u32,
    promised: u32,
    padded_promises: u32,
    settings_frames: u32,
    settings_changes: u32,
    settings_acks: u32,
    frame_change: u32,
    tags: [u8; 24],
    items: [Item; 24],
}
const _: () = assert!(size_of::<Flow>() == 328);
mod settings;

fn event(kind: u8, Item { stream, detail }: Item) -> Option<Value> {
    if stream > 0x7fff_ffff {
        return None;
    }
    Some(match kind {
        0 | 1 if stream != 0 && detail == 0 => json!({"type":"end_stream","stream_id":stream,
            "frame": if kind == 0 { "data" } else { "headers" }}),
        3 if stream != 0 => json!({"type":"rst_stream","stream_id":stream,"error_code":detail}),
        5 if stream % 2 == 1 && (2..=0x7fff_fffe).contains(&detail) && detail & 1 == 0 => {
            json!({"type":"push_promise","parent_stream_id":stream,"promised_stream_id":detail})
        }
        7 => json!({"type":"goaway","last_stream_id":stream,"error_code":detail}),
        _ => return None,
    })
}

fn render(cookie: u64, row: Flow) -> (Value, bool) {
    render_direction(cookie, &row, false, false)
}

fn render_direction(cookie: u64, row: &Flow, client: bool, settings: bool) -> (Value, bool) {
    let slots: [_; 24] = std::array::from_fn(|i| (row.tags[i], row.items[i]));
    let (mut value, partial) = tcp_observer::EventStream {
        conflicting: row.busy != 0 || row.raced != 0,
        partial: row.pos != 0
            || row.block_stream != 0
            || row.preface != 1
            || (client && row.magic != 24),
        fault: row.fault,
        port: row.port,
        segments: row.segments,
        count: row.count,
        items: &slots,
    }
    .render(cookie, |(tag, item)| {
        if client && tag != 3 {
            None
        } else if !client && settings && tag & 7 == 5 && tag >> 3 <= 16 {
            event(5, item)
        } else {
            event(tag, item)
        }
    });
    if !partial && row.continued != 0 {
        value["continued_header_blocks"] = json!(row.continued);
    }
    if !partial && row.priority_headers != 0 {
        value["priority_headers"] = json!(row.priority_headers);
    }
    if !partial && (row.padded_data != 0 || row.padded_headers != 0 || row.padded_promises != 0) {
        value["padded_frames"] = json!({"headers":row.padded_headers, "data":row.padded_data});
        if row.padded_promises != 0 {
            value["padded_frames"]["push_promise"] = json!(row.padded_promises);
        }
    }
    (value, partial)
}

fn pair(cookie: u64, server: Option<Flow>, client: Option<Flow>) -> (Value, bool) {
    pair_mode(cookie, server, client, false)
}

fn pair_settings(cookie: u64, server: Option<Flow>, client: Option<Flow>) -> (Value, bool) {
    pair_mode(cookie, server, client, true)
}

fn pair_mode(
    cookie: u64,
    server: Option<Flow>,
    client: Option<Flow>,
    settings: bool,
) -> (Value, bool) {
    let port = server.as_ref().or(client.as_ref()).map(|r| r.port);
    let side = |row: Option<&Flow>, client| {
        let Some(row) = row else {
            return (json!({"outcome":"not_observed","events":[]}), true);
        };
        if Some(row.port) != port {
            return (json!({"outcome":"conflicting","events":[]}), true);
        }
        let segments = row.segments;
        let (mut value, partial) = render_direction(cookie, row, client, settings);
        let mut direction = json!({"outcome":value["outcome"],"events":value["events"].take(),"payload_segments":segments});
        for field in [
            "continued_header_blocks",
            "padded_frames",
            "priority_headers",
        ] {
            if let Some(v) = value.get(field) {
                direction[field] = v.clone();
            }
        }
        (direction, partial)
    };
    let (sv, sp) = side(server.as_ref(), false);
    let (cl, cp) = side(client.as_ref(), true);
    let mut value =
        json!({"socket_cookie":cookie.to_string(),"local_port":port,"server":sv,"client":cl});
    let mut partial = sp || cp;
    if settings {
        let result = server
            .as_ref()
            .zip(client.as_ref())
            .filter(|_| !partial)
            .ok_or("unavailable")
            .and_then(|(s, c)| settings::join(s, c));
        value["push_settings"] = result.unwrap_or_else(|status| {
            partial = true;
            json!({"status":status})
        });
    }
    (value, partial)
}

pub fn observe_http2(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = server_spec();
    // SAFETY: Flow mirrors the integer-only h2_flow map value keyed by socket cookie.
    unsafe { tcp_observer::observe(spec, (path, port, seconds), stop, ready, render) }
}

fn server_spec() -> tcp_observer::Spec {
    tcp_observer::Spec {
        kind: "http2_server_frames",
        code: include_str!("../../../ebpf/production/http2.bpf.c"),
        headers: tcp_observer::STREAM_HEADERS,
        port_define: "HTTP2_PORT",
        program: c"h2_frames_in",
        rows: c"flows",
    }
}

pub fn observe_http2_with_client_resets(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    observe_duplex(path, port, seconds, stop, ready, false)
}

pub fn observe_http2_push_settings(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    observe_duplex(path, port, seconds, stop, ready, true)
}

fn observe_duplex(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
    settings: bool,
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: if settings {
            "http2_push_settings"
        } else {
            "http2_stream_directions"
        },
        code: if settings {
            concat!(
                "#define H2_CLIENT_RESETS 1\n#define H2_PUSH_SETTINGS 1\n",
                include_str!("../../../ebpf/production/http2.bpf.c")
            )
        } else {
            concat!(
                "#define H2_CLIENT_RESETS 1\n",
                include_str!("../../../ebpf/production/http2.bpf.c")
            )
        },
        ..server_spec()
    };
    let extra = tcp_observer::ClientEgress {
        program: c"h2_resets_out",
        rows: c"client_flows",
        render_pair: if settings { pair_settings } else { pair },
    };
    // SAFETY: flows and client_flows are identical u64 -> h2_flow maps.
    unsafe {
        tcp_observer::observe_scoped(
            spec,
            (path, port, seconds),
            stop,
            ready,
            render,
            Some(extra),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promise_id_pair_is_server_only_and_requires_a_complete_block() {
        let promise = || {
            let mut row = Flow {
                port: 10001,
                preface: 1,
                magic: 24,
                count: 1,
                ..Default::default()
            };
            row.tags[0] = 5;
            row.items[0] = Item {
                stream: 3,
                detail: 0x7fff_fffe,
            };
            row
        };
        let (row, incomplete) = pair(9, Some(promise()), Some(promise()));
        assert!(incomplete);
        assert_eq!(
            row["server"]["events"],
            json!([{"type":"push_promise","parent_stream_id":3,"promised_stream_id":0x7fff_fffe}])
        );
        assert_eq!(row["client"]["outcome"], "invalid_map_record");
        for (parent, child) in [(0, 2), (2, 4), (1, 0), (1, 3), (1, 0x8000_0002)] {
            assert!(
                event(
                    5,
                    Item {
                        stream: parent,
                        detail: child
                    }
                )
                .is_none()
            );
        }
        let (row, incomplete) = render(
            9,
            Flow {
                block_stream: 3,
                block_result: 2,
                padded_promises: 1,
                ..promise()
            },
        );
        assert!(incomplete);
        assert_eq!(row["outcome"], "partial_frame");
        assert_eq!(row["events"], json!([]));
        assert!(row.get("padded_frames").is_none());
    }

    #[test]
    fn pending_block_withholds_prior_evidence_only_in_its_direction() {
        let framed = || Flow {
            port: 10001,
            preface: 1,
            magic: 24,
            continued: 1,
            padded_headers: 2,
            priority_headers: 1,
            ..Default::default()
        };
        let pending = Flow {
            block_stream: 3,
            block_result: 1,
            ..framed()
        };
        let (row, incomplete) = pair(7, Some(pending), Some(framed()));
        assert!(incomplete);
        assert_eq!(row["server"]["outcome"], "partial_frame");
        assert_eq!(row["server"]["events"], json!([]));
        assert!(row["server"].get("continued_header_blocks").is_none());
        assert!(row["server"].get("padded_frames").is_none());
        assert!(row["server"].get("priority_headers").is_none());
        assert_eq!(row["client"]["priority_headers"], 1);
        assert_eq!(
            row["client"]["padded_frames"],
            json!({"headers":2,"data":0})
        );
        assert_eq!(row["client"]["continued_header_blocks"], 1);
    }

    #[test]
    fn missing_or_partial_client_cannot_create_a_reset_or_erase_server_evidence() {
        let server = || Flow {
            port: 10001,
            preface: 1,
            ..Default::default()
        };
        for (client, outcome) in [
            (None, "not_observed"),
            (
                Some(Flow {
                    magic: 23,
                    ..server()
                }),
                "partial_frame",
            ),
            (
                Some(Flow {
                    magic: 24,
                    pos: 9,
                    ..server()
                }),
                "partial_frame",
            ),
            (
                Some(Flow {
                    port: 10002,
                    ..server()
                }),
                "conflicting",
            ),
            (
                Some(Flow {
                    magic: 24,
                    count: 1,
                    ..server()
                }),
                "invalid_map_record",
            ),
        ] {
            let (row, incomplete) = pair(42, Some(server()), client);
            assert!(incomplete);
            assert_eq!(row["server"]["outcome"], "framed");
            assert_eq!(row["client"]["outcome"], outcome);
            assert_eq!(row["client"]["events"], json!([]));
        }
    }
}
