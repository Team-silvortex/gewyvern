//! Independent oracle: from five quiet commands include every subset of
//! replies, add one mandatory GET, permute all visible replies, end with NOOP.
use super::*;

const OPS: [&str; 7] = ["getq", "setq", "addq", "getq", "deleteq", "get", "noop"];
const STATUS: [u16; 7] = [0, 0, 2, 0, 1, 1, 0];
const RESULTS: [&str; 7] = [
    "hit",
    "stored",
    "key_exists",
    "hit",
    "not_found",
    "miss",
    "ok",
];
const TAGS: [u32; 7] = [59, 0, 988, 11, u32::MAX, 2, 34];

fn permutations(items: &mut [usize], pos: usize, out: &mut Vec<Vec<usize>>) {
    if pos == items.len() {
        let mut order = items.to_vec();
        order.push(6);
        out.push(order);
        return;
    }
    for j in pos..items.len() {
        items.swap(j, pos);
        permutations(items, pos + 1, out);
        items.swap(j, pos);
    }
}

fn row(order: &[usize]) -> Value {
    let mut events = OPS
        .iter()
        .enumerate()
        .map(|(i, op)| json!({"type":"request","operation":op,"tag":TAGS[i]}))
        .collect::<Vec<_>>();
    for &j in order {
        let mut e = json!({"type":"reply","operation":OPS[j],"tag":TAGS[j],"status":STATUS[j]});
        if j == 0 || j == 3 {
            e["value_bytes"] = json!(j);
        }
        events.push(e);
    }
    json!({"events":events})
}

#[test]
fn quiet_subset_and_reply_order_matrix() {
    let sandbox = Sandbox::new("memcached-matrix");
    let mut orders = Vec::new();
    for mask in 0..32 {
        let mut indices = (0..5).filter(|i| mask & (1 << i) != 0).collect::<Vec<_>>();
        indices.push(5);
        permutations(&mut indices, 0, &mut orders);
    }
    assert_eq!(orders.len(), 1631);
    for chunk in orders.chunks(64) {
        let rows = chunk.iter().map(|order| row(order)).collect::<Vec<_>>();
        let input =
            json!({"schema_version":1,"kind":"memcached_binary_exchange_trace","connections":rows});
        fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
        let output = report(&sandbox, true);
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{:?}",
            output.status
        );
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["assessment"], "observed");
        let n: usize = chunk.iter().map(Vec::len).sum();
        let summary = &value["exchange_summary"];
        assert_eq!(summary["requests"], chunk.len() * 7);
        assert_eq!(summary["paired_replies"], n);
        assert_eq!(summary["quiet_without_reply"], chunk.len() * 7 - n);
        assert_eq!(summary["max_consecutive_requests"], 7);
        assert_eq!(value["totals"]["misses"], chunk.len());
        let errors = chunk
            .iter()
            .flatten()
            .filter(|&&i| matches!(i, 2 | 4))
            .count();
        assert_eq!(value["totals"]["errors"], errors);
        assert_eq!(value["totals"]["quiet_errors"], errors);
        for (i, order) in chunk.iter().enumerate() {
            let obs = &value["observations"][i];
            let requests = &obs["exchange"]["requests"];
            assert_eq!(obs["replies"].as_array().unwrap().len(), order.len());
            for (k, &j) in order.iter().enumerate() {
                let r = &obs["replies"][k];
                assert_eq!(r["event_index"], 7 + k);
                assert_eq!(r["request_index"], j);
                assert_eq!(r["operation"], OPS[j]);
                assert_eq!(r["status"], STATUS[j]);
                assert_eq!(r["result"], RESULTS[j]);
                assert_eq!(requests[j]["reply_index"], 7 + k);
                assert_eq!(requests[j]["state"], "replied");
                if matches!(j, 2 | 4) {
                    let next = (k + 1..order.len())
                        .find(|&p| STATUS[order[p]] == 0)
                        .unwrap();
                    assert_eq!(r["next_success_index"], 7 + next);
                }
            }
            for j in (0..5).filter(|j| !order.contains(j)) {
                assert_eq!(requests[j]["state"], "quiet_without_reply");
                assert!(requests[j].get("reply_index").is_none());
                assert_eq!(requests[j]["boundary"]["reply_index"], 6 + order.len());
                assert_eq!(requests[j]["boundary"]["request_index"], 6);
                assert_eq!(requests[j]["boundary"]["operation"], "noop");
            }
        }
    }
    assert_runtime_roots_absent(&sandbox);
}
