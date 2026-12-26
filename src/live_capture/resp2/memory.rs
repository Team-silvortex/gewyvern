//! Exercise the original RESP2 parsing functions in memory. No BPF headers,
//! kernel, network, or Redis process. Linux also checks the real map renderers.
use super::Reply;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::OnceLock;

#[derive(Deserialize)]
pub(crate) struct Trace {
    pub state: u32,
    pub segments: u32,
    pub max_batch: u32,
    pub withheld: u32,
    pub items: Vec<u32>,
    pub times: [u64; 8],
}

pub(crate) const PIPELINE: &str =
    include_str!("../../../docs/fixtures/redis-evidence-pipeline-synthetic.json");
pub(crate) const TIMING: &str =
    include_str!("../../../docs/fixtures/redis-evidence-timing-synthetic.json");

fn compile_and_run() -> [Trace; 6] {
    let output = crate::live_capture::test_memory::run(
        "resp2",
        include_str!("../../../ebpf/production/redis_resp.bpf.c"),
        include_str!("memory.c"),
    );
    let mut rows = serde_json::Deserializer::from_slice(&output).into_iter::<Trace>();
    let traces = std::array::from_fn(|_| rows.next().unwrap().unwrap());
    assert!(rows.next().is_none());
    traces
}

pub(crate) fn traces() -> &'static [Trace; 6] {
    static TRACES: OnceLock<[Trace; 6]> = OnceLock::new();
    TRACES.get_or_init(compile_and_run)
}

#[test]
fn binary_and_error_frames_survive_all_splits_and_match_saved_shapes() {
    let [pipeline, partial, rx, tx, batch_rx, batch_tx] = traces();
    let saved: Value = serde_json::from_str(PIPELINE).unwrap();
    let timed: Value = serde_json::from_str(TIMING).unwrap();
    for (trace, row) in [
        (pipeline, &saved["connections"][0]),
        (rx, &timed["connections"][0]),
        (batch_rx, &timed["connections"][1]),
    ] {
        assert_eq!(trace.state, 0);
        assert_eq!(trace.segments, row["server_payload_segments"]);
        assert_eq!(trace.max_batch, row["max_replies_per_segment"]);
        let shapes: Vec<_> = trace
            .items
            .iter()
            .map(|&v| Reply::unpack(v).unwrap())
            .collect();
        assert_eq!(json!(shapes), row["replies"]);
    }
    assert_ne!(partial.state, 0);
    assert_eq!(partial.items, [1]);
    assert_eq!(tx.items, [2, 1, 1, 3, 4, 5, 3, 1]);
    assert_eq!(tx.withheld, 0);
    assert_eq!(batch_tx.withheld, 1);
    assert!(batch_tx.items.is_empty());
    for i in 0..8 {
        assert_eq!(
            rx.times[i] - tx.times[i],
            timed["connections"][0]["timing"]["samples"][i]["elapsed_ns"]
        );
    }
}
