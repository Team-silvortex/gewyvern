use super::{Policy, SOURCE, serial};
use crate::evidence::redis::{InputError, Observed, Reply, read, replies};
use serde_json::json;

const TIMING: &str = include_str!("../../../../docs/fixtures/redis-evidence-timing-synthetic.json");
const PIPELINE: &str =
    include_str!("../../../../docs/fixtures/redis-evidence-pipeline-synthetic.json");

fn changed(old: &str, new: &str) -> Policy {
    assert_eq!(SOURCE.matches(old).count(), 1);
    Policy::compile(&SOURCE.replace(old, new)).unwrap()
}

#[test]
fn an_edited_selector_can_reject_a_whole_connection_but_cannot_create_samples() {
    let policy = changed(":measured, 1, 8,", ":measured, 1, 7,");
    assert_eq!(
        read(TIMING, &policy).unwrap_err(),
        InputError::InvalidTiming(0)
    );
    let policy = changed(":BRPOP, 2,", ":BRPOP, 3,");
    assert_eq!(
        read(TIMING, &policy).unwrap_err(),
        InputError::InvalidTiming(0)
    );
    let report = read(TIMING, serial().unwrap()).unwrap();
    assert_eq!(report.timing_summary.unwrap().measured_connections, 1);
    let policy = changed(
        ":request_not_isolated, :state.framed",
        ":request_not_isolated, :state.withheld",
    );
    assert_eq!(
        read(TIMING, &policy).unwrap_err(),
        InputError::InvalidTiming(1)
    );

    let policy = changed("extra: :zero_byte_bulk", "extra: :empty_arrays");
    let report = read(PIPELINE, &policy).unwrap();
    assert_eq!(
        (report.replies.zero_byte_bulk, report.replies.empty_arrays),
        (0, 2)
    );
    assert!(
        report.observations[0]
            .replies
            .iter()
            .all(|r| r.request.is_none())
    );
}

#[test]
fn saved_and_producer_matrices_agree_including_historical_unknown_leaf_counts() {
    let policy = serial().unwrap();
    let mut shapes = vec![
        Reply::Error,
        Reply::SimpleString,
        Reply::Integer,
        Reply::NullBulk,
        Reply::NullArray,
        Reply::bulk(0).unwrap(),
        Reply::bulk(65536).unwrap(),
        Reply::bulk(16 << 20).unwrap(),
    ];
    for elements in 0..=128 {
        for errors in [None, Some(0), Some(1), Some(elements * 128)] {
            if let Some(reply) = Reply::array(elements, errors) {
                shapes.push(reply);
            }
        }
    }
    for reply in shapes {
        let mut frame = json!(reply);
        if frame["error_frames"].is_null() {
            frame.as_object_mut().unwrap().remove("error_frames");
        }
        let observed: Observed = replies(json!([frame])).unwrap()[0];
        for command in [
            "GET",
            "AUTH",
            "PING",
            "BLPOP",
            "BRPOP",
            "get",
            "summary",
            "capture_loss",
            "",
        ] {
            assert_eq!(
                policy.accepts(command, observed),
                reply.accepts(command),
                "{command} {reply:?}"
            );
        }
    }
}

#[test]
fn internal_symbols_are_not_wire_shapes_or_free_form_rules() {
    for kind in ["paired", "loss", "unavailable", "framed", "summary", "GET"] {
        assert!(replies(json!([{"type":kind}])).is_err(), "{kind}");
    }
    for (old, new) in [
        (":GET,", ":get,"),
        (":state.bulk_string", ":state.hit"),
        (":clean,", ":unchecked,"),
        ("next: :paired", "next: :accepted"),
        ("count: :bulk_strings", "count: :bulk_bytes"),
        ("extra: :zero_byte_bulk", "extra: :top_level"),
        ("extra: :zero_byte_bulk", "tally: :zero_byte_bulk"),
    ] {
        assert!(Policy::compile(&SOURCE.replace(old, new)).is_err(), "{new}");
    }
}

#[test]
fn generated_counters_are_one_to_one_and_ordered() {
    use super::Decision;
    use crate::evidence::machine::tests::bank;
    bank(SOURCE, "count", |d: Decision, b| d.count.increment(b));
    bank(SOURCE, "extra", |d: Decision, b| d.extra.increment(b));
}
