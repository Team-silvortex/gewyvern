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
    count: u8,
    settings_frames: u8,
    settings_acks: u8,
    frame_change: u8,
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
    settings_changes: u32,
    tags: [u8; 24],
    items: [Item; 24],
    data_frames: u32,
    window_octets: [u64; 2],
    window_frames: [u32; 2],
    data_flow_octets: u64,
    data_padding_overhead: u64,
}
const _: () = assert!(size_of::<Flow>() == 360 && std::mem::offset_of!(Flow, data_frames) == 316);
mod settings;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Detail {
    Basic,
    PushSettings,
    StreamFlow,
}

fn flow_event(tag: u8, Item { stream, detail }: Item) -> Option<Value> {
    if stream > 0x7fff_ffff {
        return None;
    }
    if tag == 18 && (1..=0x7fff_ffff).contains(&detail) {
        return Some(json!({"type":"window_update","stream_id":stream,"increment_octets":detail}));
    }
    let (length, overhead) = (detail & 0xffff, detail >> 16);
    if matches!(tag, 16 | 17)
        && stream != 0
        && length <= 16384
        && overhead <= length
        && overhead <= 256
    {
        return Some(
            json!({"type":"data","stream_id":stream,"flow_controlled_octets":length,
            "data_octets":length-overhead,"end_stream":tag==17}),
        );
    }
    None
}

// Only the trace mode retains every DATA and WINDOW_UPDATE. Check its two
// representations against each other before publishing either one.
fn trace_matches_totals(row: &Flow) -> bool {
    let (mut frames, mut octets, mut padding, mut padded) = (0, 0u64, 0u64, 0);
    let (mut updates, mut credit) = ([0; 2], [0u64; 2]);
    for (&tag, item) in row.tags.iter().zip(&row.items).take(row.count as usize) {
        match tag {
            16 | 17 => {
                frames += 1;
                octets += u64::from(item.detail & 0xffff);
                padding += u64::from(item.detail >> 16);
                padded += u32::from(item.detail >> 16 != 0);
            }
            18 => {
                let scope = usize::from(item.stream != 0);
                updates[scope] += 1;
                credit[scope] += u64::from(item.detail);
            }
            _ => {}
        }
    }
    (frames, octets, padding, padded, updates, credit)
        == (
            row.data_frames,
            row.data_flow_octets,
            row.data_padding_overhead,
            row.padded_data,
            row.window_frames,
            row.window_octets,
        )
}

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
    render_direction(cookie, &row, false, Detail::Basic)
}

fn render_direction(cookie: u64, row: &Flow, client: bool, mode: Detail) -> (Value, bool) {
    let slots: [_; 24] = std::array::from_fn(|i| (row.tags[i], row.items[i]));
    // Each SYN-anchored direction starts at the RFC default, independently.
    let mut initial = 65535;
    let (mut value, partial) = tcp_observer::EventStream {
        conflicting: row.busy != 0 || row.raced != 0,
        partial: row.pos != 0
            || row.block_stream != 0
            || row.preface != 1
            || (client && row.magic != 24),
        fault: row.fault,
        port: row.port,
        segments: row.segments,
        count: row.count.into(),
        items: &slots,
    }
    .render(cookie, |(tag, item)| {
        if mode == Detail::StreamFlow && tag == 19 {
            if item.stream != 0 || item.detail > 0x7fff_ffff {
                return None;
            }
            let previous = std::mem::replace(&mut initial, item.detail);
            Some(
                json!({"type":"settings_initial_window_size","initial_window_octets":item.detail,
                "delta_octets":i64::from(item.detail)-i64::from(previous)}),
            )
        } else if mode == Detail::StreamFlow && matches!(tag, 16..=18) {
            flow_event(tag, item)
        } else if (client && tag != 3) || (mode == Detail::StreamFlow && tag == 0) {
            None
        } else if !client && mode == Detail::PushSettings && tag & 7 == 5 && tag >> 3 <= 16 {
            event(5, item)
        } else {
            event(tag, item)
        }
    });
    if value["outcome"] == "sequence_discontinuity" {
        value["sequence_context"] = json!({
            "delta_from_expected":row.last as i32, "payload_octets":row.error & 0xffff,
            "tcp_flags":(row.error >> 16) & 0xff, "previous_close_flags":row.error >> 24
        });
    }
    if !partial {
        let padded = u64::from(row.padded_data);
        let overhead = row.data_padding_overhead;
        let total = row.data_flow_octets;
        if (mode == Detail::StreamFlow && !trace_matches_totals(row))
            || row.padded_data > row.data_frames
            || !(padded..=padded * 256).contains(&overhead)
            || !(overhead..=u64::from(row.data_frames) * 16384).contains(&total)
        {
            value["outcome"] = json!("invalid_map_record");
            value["events"] = json!([]);
            return (value, true);
        }
        let mut updates = json!({});
        for (i, scope) in ["connection", "streams"].into_iter().enumerate() {
            let (frames, octets) = (u64::from(row.window_frames[i]), row.window_octets[i]);
            if !(frames..=frames * 0x7fff_ffff).contains(&octets) {
                value["outcome"] = json!("invalid_map_record");
                value["events"] = json!([]);
                return (value, true);
            }
            if frames != 0 {
                updates[scope] = json!({"frames":frames, "increment_octets":octets.to_string()});
            }
        }
        if row.window_frames != [0; 2] {
            value["window_updates"] = updates;
        }
        if row.data_frames != 0 {
            value["data_accounting"] = json!({"frames":row.data_frames,
                "flow_controlled_octets":total.to_string(), "data_octets":(total-overhead).to_string(),
                "padding_overhead_octets":overhead.to_string()});
        }
    }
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
    pair_mode(cookie, server, client, Detail::Basic)
}

fn pair_settings(cookie: u64, server: Option<Flow>, client: Option<Flow>) -> (Value, bool) {
    pair_mode(cookie, server, client, Detail::PushSettings)
}

fn pair_flow(cookie: u64, server: Option<Flow>, client: Option<Flow>) -> (Value, bool) {
    pair_mode(cookie, server, client, Detail::StreamFlow)
}

fn pair_mode(
    cookie: u64,
    server: Option<Flow>,
    client: Option<Flow>,
    mode: Detail,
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
        let (mut value, partial) = render_direction(cookie, row, client, mode);
        let mut direction = json!({"outcome":value["outcome"],"events":value["events"].take(),"payload_segments":segments});
        for field in [
            "sequence_context",
            "continued_header_blocks",
            "padded_frames",
            "priority_headers",
            "window_updates",
            "data_accounting",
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
    if mode == Detail::PushSettings {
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
    observe_duplex(path, port, seconds, stop, ready, Detail::Basic)
}

pub fn observe_http2_push_settings(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    observe_duplex(path, port, seconds, stop, ready, Detail::PushSettings)
}

pub fn observe_http2_stream_flow(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    observe_duplex(path, port, seconds, stop, ready, Detail::StreamFlow)
}

fn observe_duplex(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
    mode: Detail,
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: match mode {
            Detail::PushSettings => "http2_push_settings",
            Detail::Basic => "http2_stream_directions",
            Detail::StreamFlow => "http2_stream_flow",
        },
        code: match mode {
            Detail::PushSettings => concat!(
                "#define H2_CLIENT_RESETS 1\n#define H2_PUSH_SETTINGS 1\n",
                include_str!("../../../ebpf/production/http2.bpf.c")
            ),
            Detail::StreamFlow => concat!(
                "#define H2_CLIENT_RESETS 1\n#define H2_STREAM_FLOW 1\n",
                include_str!("../../../ebpf/production/http2.bpf.c")
            ),
            Detail::Basic => concat!(
                "#define H2_CLIENT_RESETS 1\n",
                include_str!("../../../ebpf/production/http2.bpf.c")
            ),
        },
        ..server_spec()
    };
    let extra = tcp_observer::ClientEgress {
        program: c"h2_resets_out",
        rows: c"client_flows",
        render_pair: match mode {
            Detail::Basic => |k, s, c, _| pair(k, s, c),
            Detail::PushSettings => |k, s, c, _| pair_settings(k, s, c),
            Detail::StreamFlow => |k, s, c, _| pair_flow(k, s, c),
        },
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
    fn sequence_context_is_first_fault_metadata_not_frame_evidence() {
        let bad = || Flow {
            port: 1234,
            fault: 1,
            last: (-19_i32) as u32,
            error: (0x18 << 16) | 19,
            closed: 1,
            data_frames: 9,
            count: 1,
            ..Default::default()
        };
        let good = || Flow {
            port: 1234,
            preface: 1,
            magic: 24,
            ..Default::default()
        };
        let (v, incomplete) = render(1, bad());
        assert!(incomplete);
        let context = json!({"delta_from_expected":-19,"payload_octets":19,
            "tcp_flags":24,"previous_close_flags":0});
        assert_eq!(v["sequence_context"], context);
        assert_eq!(v["events"], json!([]));
        assert!(v.get("data_accounting").is_none());
        for mode in [Detail::Basic, Detail::StreamFlow, Detail::PushSettings] {
            let (v, incomplete) = pair_mode(1, Some(good()), Some(bad()), mode);
            assert!(incomplete);
            assert_eq!(v["client"]["sequence_context"], context);
            assert_eq!(v["server"]["outcome"], "framed");
            assert!(v["server"].get("sequence_context").is_none());
        }
        for row in [Flow { raced: 1, ..bad() }, Flow { fault: 2, ..bad() }] {
            assert!(render(1, row).0.get("sequence_context").is_none());
        }
    }

    #[test]
    fn initial_window_changes_require_stream_flow_and_a_valid_setting() {
        for (stream, detail) in [(0, 0), (1, 0), (0, 0x8000_0000)] {
            let mut row = Flow {
                preface: 1,
                count: 1,
                ..Default::default()
            };
            row.tags[0] = 19;
            row.items[0] = Item { stream, detail };
            for mode in [Detail::Basic, Detail::PushSettings, Detail::StreamFlow] {
                let (v, partial) = render_direction(1, &row, false, mode);
                if mode == Detail::StreamFlow && stream == 0 && detail == 0 {
                    assert!(!partial);
                    assert_eq!(v["events"][0]["delta_octets"], -65535);
                } else {
                    assert!(partial);
                    assert_eq!(v["outcome"], "invalid_map_record");
                    assert_eq!(v["events"], json!([]));
                }
            }
        }
    }

    #[test]
    fn stream_flow_rejects_invalid_frame_metadata_and_keeps_tags_mode_scoped() {
        for (tag, stream, detail) in [
            (16, 0, 0),
            (16, 1, 16385),
            (17, 1, 1 << 16),
            (16, 1, (257 << 16) | 512),
            (18, 3, 0),
            (18, 0, 0x8000_0000),
            (18, 0x8000_0000, 1),
        ] {
            assert!(flow_event(tag, Item { stream, detail }).is_none());
        }
        let mut server = Flow {
            preface: 1,
            count: 1,
            data_frames: 1,
            data_flow_octets: 256,
            data_padding_overhead: 256,
            padded_data: 1,
            ..Default::default()
        };
        server.tags[0] = 17;
        server.items[0] = Item {
            stream: 3,
            detail: (256 << 16) | 256,
        };
        let (value, partial) = render_direction(1, &server, false, Detail::StreamFlow);
        assert!(!partial);
        assert_eq!(
            value["events"][0],
            json!({"type":"data","stream_id":3,"end_stream":true,
            "flow_controlled_octets":256,"data_octets":0})
        );
        for detail in [Detail::Basic, Detail::PushSettings] {
            assert!(render_direction(1, &server, false, detail).1);
        }
        server.data_flow_octets += 1;
        let (value, partial) = render_direction(1, &server, false, Detail::StreamFlow);
        assert!(partial);
        assert_eq!(value["outcome"], "invalid_map_record");
        assert_eq!(value["events"], json!([]));
        assert!(value.get("data_accounting").is_none());
    }

    #[test]
    fn data_totals_are_exact_and_invalid_records_do_not_hide_the_peer() {
        let framed = || Flow {
            port: 10001,
            preface: 1,
            magic: 24,
            ..Default::default()
        };
        for (frames, padded, total, overhead) in [
            (0, 0, 1, 0),
            (1, 2, 2, 2),
            (1, 1, 1, 0),
            (1, 1, 257, 257),
            (1, 1, 1, 2),
            (1, 0, 16385, 0),
            (1, 0, 1, u64::MAX),
        ] {
            let bad = Flow {
                data_frames: frames,
                padded_data: padded,
                data_flow_octets: total,
                data_padding_overhead: overhead,
                window_frames: [1, 0],
                window_octets: [1, 0],
                ..framed()
            };
            let good = Flow {
                data_frames: 1 << 20,
                data_flow_octets: 1 << 34,
                ..framed()
            };
            let (v, incomplete) = pair(1, Some(bad), Some(good));
            assert!(incomplete);
            assert_eq!(v["server"]["outcome"], "invalid_map_record");
            for field in ["data_accounting", "window_updates", "padded_frames"] {
                assert!(v["server"].get(field).is_none());
            }
            assert_eq!(v["client"]["data_accounting"]["data_octets"], "17179869184");
        }
        assert!(render(1, framed()).0.get("data_accounting").is_none());
    }

    #[test]
    fn invalid_window_summary_withholds_only_affected_direction() {
        for (count, sum) in [(0, 1), (2, 1), (1, 0x8000_0000)] {
            let framed = || Flow {
                port: 10001,
                preface: 1,
                magic: 24,
                ..Default::default()
            };
            let mut row = framed();
            row.count = 1;
            row.tags[0] = 1;
            row.items[0] = Item {
                stream: 1,
                detail: 0,
            };
            row.window_frames[1] = count;
            row.window_octets[1] = sum;
            let (value, incomplete) = pair(5, Some(row), Some(framed()));
            assert!(incomplete);
            assert_eq!(value["server"]["outcome"], "invalid_map_record");
            assert_eq!(value["server"]["events"], json!([]));
            assert!(value["server"].get("window_updates").is_none());
            assert_eq!(value["client"]["outcome"], "framed");
        }
    }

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
