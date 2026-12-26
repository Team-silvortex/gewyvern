use super::*;
use crate::evidence::Assessment;
use crate::evidence::redis::{Report, diagnose};
use crate::live_capture::resp2::memory::{PIPELINE, TIMING, Trace, traces};

fn flow(trace: &Trace, port: u32) -> TimedFlow {
    let mut flow = TimedFlow {
        base: Flow {
            port,
            segments: trace.segments,
            state: trace.state,
            max_batch: trace.max_batch,
            count: trace.items.len() as u32,
            ..Flow::default()
        },
        times: trace.times,
        withheld: trace.withheld,
        reserved: 0,
    };
    flow.base.items[..trace.items.len()].copy_from_slice(&trace.items);
    flow
}

fn saved(row: (Value, bool)) -> Value {
    tcp_observer::synthetic_report(
        "redis_resp2_request_timing",
        "ipv4_loopback_client_bidirectional",
        row,
    )
}

fn read(saved: &Value) -> Report {
    diagnose(&saved.to_string()).expect("the offline reader must accept real producer rows")
}

#[test]
fn real_renderers_match_the_synthetic_pipeline_and_both_timing_rows() {
    let [pipeline, _, rx, tx, batch_rx, batch_tx] = traces();
    let ingress = tcp_observer::synthetic_report(
        "redis_resp2_reply_frames",
        "ipv4_loopback_client_ingress",
        render(84035001, flow(pipeline, 53101).base),
    );
    let expected: Value = serde_json::from_str(PIPELINE).unwrap();
    assert_eq!(ingress["connections"], expected["connections"]);
    let report = read(&ingress);
    assert_eq!(
        (report.replies.errors, report.replies.array_error_frames),
        (1, Some(2))
    );
    assert_eq!(report.replies.bulk_bytes, 17);

    let mut mixed = saved(pair(84035002, Some(flow(rx, 53102)), Some(flow(tx, 53102))));
    let (batch, incomplete) = pair(
        84035003,
        Some(flow(batch_rx, 53103)),
        Some(flow(batch_tx, 53103)),
    );
    assert!(!incomplete);
    mixed["connections"].as_array_mut().unwrap().push(batch);
    suppress_on_loss(&mut mixed);
    let expected: Value = serde_json::from_str(TIMING).unwrap();
    assert_eq!(mixed["connections"], expected["connections"]);
    let before = read(&mixed).timing_summary.unwrap();
    assert_eq!(before.elapsed_ns.samples, 8);
    assert_eq!(before.uncorrelated_replies, 3);

    mixed["counters"]["missing_cookie"] = json!(1);
    mixed["incomplete"] = json!(true);
    suppress_on_loss(&mut mixed);
    let report = read(&mixed);
    let after = report.timing_summary.unwrap();
    assert_eq!(report.assessment, Assessment::Gaps);
    assert_eq!(after.elapsed_ns.samples, 0);
    assert_eq!(after.unavailable_by_reason["capture_loss"], 2);
    assert_eq!(after.uncorrelated_replies, 11);
}

#[test]
fn missing_anchors_and_split_body_terminator_keep_their_real_producer_semantics() {
    let [_, partial, rx, tx, ..] = traces();
    for (row, outcome, count) in [
        (
            pair(1, None, Some(flow(tx, 53301))),
            "missing_server_anchor",
            0,
        ),
        (pair(2, Some(flow(rx, 53302)), None), "framed", 8),
        (
            pair(3, Some(flow(partial, 53303)), Some(flow(tx, 53303))),
            "partial_frame",
            0,
        ),
    ] {
        let report = read(&saved(row));
        assert_eq!(report.assessment, Assessment::Gaps);
        assert_eq!(report.observations[0].outcome, outcome);
        assert_eq!(report.replies.top_level, count);
        assert_eq!(report.timing_summary.unwrap().elapsed_ns.samples, 0);
    }
}
