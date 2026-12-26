use super::*;
use crate::live_capture::memcached::Reply;
use serde_json::Value;
use std::sync::atomic::AtomicBool;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Item {
    op: u8,
    key_bytes: u8,
    status: u16,
    value_bytes: u32,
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
    pos: u32,
    op: u32,
    extras: u32,
    key_len: u32,
    status: u32,
    length: u32,
    left: u32,
    count: u32,
    closed: u32,
    segments: u32,
    max_batch: u32,
    frames: u32,
    stat_entries: u32,
    stat_id: u32,
    frame_id: u32,
    items: [Item; 32],
}
const _: () = assert!(size_of::<Item>() == 8 && size_of::<Flow>() == 352);

fn event(item: Item) -> Option<Value> {
    let reply = Reply::from_item(item.op, item.status, item.key_bytes, item.value_bytes)?;
    serde_json::to_value(reply).ok()
}

fn render(cookie: u64, row: Flow) -> (Value, bool) {
    let (mut report, incomplete) = tcp_observer::EventStream {
        conflicting: row.busy != 0 || row.raced != 0,
        partial: row.pos != 0 || row.left != 0 || row.stat_entries != 0,
        port: row.port,
        fault: row.fault,
        segments: row.segments,
        count: row.count,
        items: &row.items,
    }
    .render(cookie, event);
    report["max_replies_per_segment"] = row.max_batch.into();
    (report, incomplete)
}
pub fn observe_memcached(
    path: &Path,
    port: u16,
    seconds: u32,
    stop: &AtomicBool,
    ready: impl FnOnce(),
) -> Result<(Value, bool), CaptureError> {
    let spec = tcp_observer::Spec {
        kind: "memcached_binary_replies",
        code: include_str!("../../../ebpf/production/memcached.bpf.c"),
        headers: tcp_observer::STREAM_HEADERS,
        port_define: "MC_PORT",
        program: c"mc_binary_in",
        rows: c"flows",
    };
    // SAFETY: Flow matches struct mc_flow and uses u64 socket cookie keys.
    unsafe { tcp_observer::observe(spec, (path, port, seconds), stop, ready, render) }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const STAT: u8 = 0x10;
    const QUIT: u8 = 0x07;
    const QUITQ: u8 = 0x17;
    const FLUSH: u8 = 0x08;
    const GETK: u8 = 0x0c;
    const GETKQ: u8 = 0x0d;
    const SETQ: u8 = 0x11;
    const ADDQ: u8 = 0x12;
    const REPLACEQ: u8 = 0x13;
    const DELETEQ: u8 = 0x14;
    const INCRQ: u8 = 0x15;
    const DECRQ: u8 = 0x16;
    const FLUSHQ: u8 = 0x18;
    const APPENDQ: u8 = 0x19;
    const PREPENDQ: u8 = 0x1a;
    const TOUCH: u8 = 0x1c;
    const GAT: u8 = 0x1d;
    const GATQ: u8 = 0x1e;

    #[test]
    fn linux_report_roundtrips_and_withholds_incomplete_sockets() {
        use crate::evidence::memcached::diagnose;
        use crate::live_capture::memcached::memory::{BACKEND, traces};
        let expected: Value = serde_json::from_str(BACKEND).unwrap();
        for (i, trace) in traces().iter().enumerate() {
            let mut flow = Flow {
                port: 49321 + i as u32,
                pos: trace.pos,
                left: trace.left,
                stat_entries: trace.stat_entries,
                segments: trace.segments,
                max_batch: trace.peak,
                count: trace.items.len() as u32,
                ..Flow::default()
            };
            for (item, &(op, status, key_bytes, value_bytes)) in
                flow.items.iter_mut().zip(&trace.items)
            {
                *item = Item {
                    op,
                    status,
                    key_bytes,
                    value_bytes,
                };
            }
            let raw = tcp_observer::synthetic_report(
                "memcached_binary_replies",
                "ipv4_loopback_client_ingress",
                render(8170401 + i as u64, flow),
            );
            let result = diagnose(&raw.to_string()).unwrap();
            assert!(result.exchange_summary.is_none());
            if i < 2 {
                assert_eq!(raw["connections"][0], expected["connections"][i]);
                assert_eq!(result.incomplete, Some(false));
            } else {
                assert_eq!(result.observations[0].outcome, "partial_frame");
                assert!(result.observations[0].replies.is_empty());
                assert_eq!(result.gap_connection_indexes, [0]);
            }
        }
    }

    #[test]
    fn stat_exports_a_bounded_completed_count_not_content() {
        let item = Item {
            op: STAT,
            value_bytes: 4096,
            ..Item::default()
        };
        assert_eq!(
            event(item),
            Some(json!({"operation":"stat","status":0,"result":"complete","entries":4096}))
        );
        assert!(
            event(Item {
                value_bytes: 4097,
                ..item
            })
            .is_none()
        );
        assert!(event(Item { status: 1, ..item }).is_none());
        assert!(
            event(Item {
                key_bytes: 1,
                ..item
            })
            .is_none()
        );
    }
    #[test]
    fn empty_acknowledgements_report_only_observed_replies() {
        for (op, name) in [
            (FLUSH, "flush"),
            (FLUSHQ, "flushq"),
            (QUIT, "quit"),
            (QUITQ, "quitq"),
        ] {
            for (status, result) in [(0, "ok"), (0x20, "error")] {
                let item = Item {
                    op,
                    status,
                    ..Item::default()
                };
                assert_eq!(
                    event(item),
                    Some(json!({"operation":name,"status":status,"result":result}))
                );
                assert!(
                    event(Item {
                        value_bytes: 1,
                        ..item
                    })
                    .is_none()
                );
                assert!(
                    event(Item {
                        key_bytes: 1,
                        ..item
                    })
                    .is_none()
                );
            }
        }
    }
    #[test]
    fn expiry_replies_do_not_imply_a_ttl_or_expose_flags() {
        for (op, name) in [(GAT, "gat"), (GATQ, "gatq")] {
            let item = Item {
                op,
                ..Item::default()
            };
            assert_eq!(
                event(item),
                Some(json!({"operation":name,"status":0,"result":"hit","value_bytes":0}))
            );
            assert!(
                event(Item {
                    key_bytes: 1,
                    ..item
                })
                .is_none()
            );
            assert_eq!(
                event(Item { status: 1, ..item }),
                Some(json!({"operation":name,"status":1,"result":"miss"}))
            );
        }
        let item = Item {
            op: TOUCH,
            ..Item::default()
        };
        assert_eq!(
            event(item),
            Some(json!({"operation":"touch","status":0,"result":"touched"}))
        );
        assert!(
            event(Item {
                value_bytes: 4,
                ..item
            })
            .is_none()
        );
    }
    #[test]
    fn keyed_hits_validate_lengths_without_changing_unkeyed_reports() {
        let decode = |op, status, key_bytes, value_bytes| {
            event(Item {
                op,
                status,
                key_bytes,
                value_bytes,
            })
        };
        for op in [GETK, GETKQ] {
            assert_eq!(decode(op, 0, 250, 0).unwrap()["value_bytes"], 0);
            assert!(decode(op, 0, 250, 16 * 1024 * 1024 - 254).is_some());
            assert!(decode(op, 0, 250, 16 * 1024 * 1024 - 253).is_none());
            assert!(decode(op, 0, 0, 4).is_none());
            assert!(decode(op, 0, 251, 1).is_none());
            assert!(decode(op, 1, 1, 0).is_none());
            assert!(decode(op, 1, 0, 1).is_none());
            assert_eq!(decode(op, 1, 0, 0).unwrap()["result"], "miss");
        }
        assert!(decode(0, 0, 7, 0).is_none());
        assert!(decode(9, 0, 0, 0).unwrap().get("key_bytes").is_none());
    }
    #[test]
    fn an_empty_value_is_not_a_miss_or_an_error_body() {
        let decode = |op, status, bytes| {
            event(Item {
                op,
                status,
                key_bytes: 0,
                value_bytes: bytes,
            })
        };
        assert_eq!(decode(0, 0, 0).unwrap()["result"], "hit");
        assert_eq!(decode(0, 1, 0).unwrap()["result"], "miss");
        assert_eq!(decode(4, 1, 0).unwrap()["result"], "not_found");
        assert_eq!(decode(1, 0, 1), None);
        assert_eq!(decode(0, 1, 4), None);
        assert_eq!(decode(0x1b, 0, 0), None);
        assert_eq!(decode(0, 0, 16 * 1024 * 1024), None);
        assert_eq!(decode(1, 0x1234, 0).unwrap()["status"], 0x1234);
    }

    #[test]
    fn explicit_quiet_mutation_replies_keep_the_opcode_and_hide_the_body() {
        for (op, name, success) in [
            (SETQ, "setq", "stored"),
            (ADDQ, "addq", "stored"),
            (REPLACEQ, "replaceq", "stored"),
            (DELETEQ, "deleteq", "deleted"),
            (APPENDQ, "appendq", "stored"),
            (PREPENDQ, "prependq", "stored"),
        ] {
            for (status, result) in [
                (0, success),
                (1, "not_found"),
                (2, "key_exists"),
                (3, "too_large"),
                (5, "not_stored"),
                (0x1234, "error"),
            ] {
                let item = Item {
                    op,
                    status,
                    key_bytes: 0,
                    value_bytes: 0,
                };
                assert_eq!(
                    event(item),
                    Some(json!({"operation":name,"status":status,"result":result}))
                );
                assert!(
                    event(Item {
                        value_bytes: 1,
                        ..item
                    })
                    .is_none()
                );
            }
        }
    }

    #[test]
    fn counters_report_only_operation_and_wire_status() {
        for (op, name) in [
            (5, "increment"),
            (6, "decrement"),
            (INCRQ, "incrementq"),
            (DECRQ, "decrementq"),
        ] {
            for (status, result) in [
                (0, "ok"),
                (1, "not_found"),
                (6, "non_numeric"),
                (77, "error"),
            ] {
                let item = Item {
                    op,
                    status,
                    key_bytes: 0,
                    value_bytes: 0,
                };
                assert_eq!(
                    event(item),
                    Some(json!({"operation":name,"status":status,"result":result}))
                );
                assert!(
                    event(Item {
                        value_bytes: 8,
                        ..item
                    })
                    .is_none()
                );
            }
        }
    }
}
