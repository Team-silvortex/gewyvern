use super::{Policy, SOURCE, Stage, binary};
use crate::evidence::{
    Assessment,
    memcached::{Operation, Reply, State, read},
};
use serde_json::json;

const MULTIGET: &str =
    include_str!("../../../../docs/fixtures/memcached-evidence-multiget-synthetic.json");
const BACKEND: &str =
    include_str!("../../../../docs/fixtures/memcached-evidence-backend-synthetic.json");

fn changed(old: &str, new: &str) -> Policy {
    assert_eq!(SOURCE.matches(old).count(), 1);
    Policy::compile(&SOURCE.replace(old, new)).unwrap()
}

#[test]
fn a_weaker_marker_changes_the_slot_that_would_have_been_reused() {
    let policy = changed(
        ":getk, next: :replied, fence: :run",
        ":getk, next: :replied",
    );
    let report = read(MULTIGET, &policy).unwrap();
    assert_eq!(report.assessment, Assessment::Gaps);
    let summary = report.exchange_summary.unwrap();
    assert_eq!(
        (summary.ambiguous_requests, summary.ambiguous_replies),
        (2, 1)
    );
    assert_eq!(summary.pending_requests, 1);
    let rows = &report.observations[0].exchange.as_ref().unwrap().requests;
    assert_eq!(rows[0].state, State::Ambiguous);
    assert_eq!(rows[4].state, State::Ambiguous);
    assert_eq!(rows[2].state, State::Pending);
    assert!(rows[2].boundary.is_none());

    let report = read(MULTIGET, binary().unwrap()).unwrap();
    assert_eq!(report.assessment, Assessment::Observed);
    assert_eq!(report.exchange_summary.unwrap().quiet_without_reply, 2);
}

#[test]
fn changing_a_counter_reaches_both_sources_without_changing_the_observation() {
    let policy = changed("extra: :empty_hits", "extra: :misses");
    for text in [BACKEND, MULTIGET] {
        let before = read(text, binary().unwrap()).unwrap();
        let after = read(text, &policy).unwrap();
        assert_eq!(before.totals.empty_hits, 1);
        assert_eq!(after.totals.empty_hits, 0);
        assert_eq!(after.totals.misses, before.totals.misses + 1);
        assert_eq!(json!(before.observations), json!(after.observations));
    }
}

#[test]
fn status_table_matches_all_observed_opcodes_and_preserves_error_recovery() {
    let policy = binary().unwrap();
    let mut cases = 0;
    for opcode in 0..=u8::MAX {
        for status in [0, 1, 2, 3, 5, 6, u16::MAX] {
            let key = u8::from(matches!(opcode, 12 | 13) && status == 0);
            if let Some(r) = Reply::from_item(opcode, status, key, 0) {
                let action = policy.step(Stage::Status, None, r.operation, Some(r));
                assert_eq!(
                    action.result == Some(super::ResultKind::Success),
                    status == 0,
                    "{r:?}"
                );
                assert_eq!(
                    action.result == Some(super::ResultKind::Failure),
                    r.is_error(),
                    "{r:?}"
                );
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 30 * 7);
}

#[test]
fn compact_operation_ids_preserve_the_wire_table_and_name_sorted_maps() {
    const WIRE: [&str; 31] = [
        "get",
        "set",
        "add",
        "replace",
        "delete",
        "increment",
        "decrement",
        "quit",
        "flush",
        "getq",
        "noop",
        "version",
        "getk",
        "getkq",
        "append",
        "prepend",
        "stat",
        "setq",
        "addq",
        "replaceq",
        "deleteq",
        "incrementq",
        "decrementq",
        "quitq",
        "flushq",
        "appendq",
        "prependq",
        "",
        "touch",
        "gat",
        "gatq",
    ];
    let mut keys = Vec::new();
    for code in 0..=u8::MAX {
        let name = WIRE
            .get(usize::from(code))
            .copied()
            .filter(|s| !s.is_empty());
        let item = Reply::from_item(code, 1, 0, 0);
        assert_eq!(item.map(|r| r.operation.name()), name, "opcode {code}");
        if let Some(r) = item {
            let op = r.operation;
            assert_eq!(json!(op), op.name());
            assert_eq!(serde_json::from_value::<Operation>(json!(op)).unwrap(), op);
            assert_eq!(op.quiet(), op.name().ends_with('q'));
            keys.push(op);
        }
    }
    keys.sort();
    assert!(keys.windows(2).all(|w| w[0].name() < w[1].name()));
    for bad in [
        json!(0),
        json!(1),
        json!(null),
        json!(""),
        json!("GET"),
        json!({"get":null}),
        json!(["get"]),
    ] {
        assert!(
            serde_json::from_str::<Operation>(&bad.to_string()).is_err(),
            "{bad}"
        );
        assert!(
            serde_json::from_value::<Operation>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn unknown_operations_and_host_owned_fields_fail_at_binding() {
    for (old, new) in [
        (":noop,", ":nopp,"),
        (":getq,", ":readq,"),
        (":state.pending", ":state.waiting"),
        ("fence: :run", "fence: :all"),
        ("next: :ambiguous", "next: :success"),
        ("count: :hits", "count: :hit_value_bytes"),
        ("tally: :paired_replies", "tally: :max_consecutive_requests"),
        ("extra: :quiet_errors", "extra: :by_operation"),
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
    bank(SOURCE, "tally", |d: Decision, b| d.tally.increment(b));
}
