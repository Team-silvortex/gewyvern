use super::{Policy, SOURCE, Stage, compiled};
use crate::{Operation, Reply, State, read};
use gewyvern_evidence::Assessment;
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

    let report = read(MULTIGET, compiled()).unwrap();
    assert_eq!(report.assessment, Assessment::Observed);
    assert_eq!(report.exchange_summary.unwrap().quiet_without_reply, 2);
}

#[test]
fn changing_a_counter_reaches_both_sources_without_changing_the_observation() {
    let policy = changed("extra: :empty_hits", "extra: :misses");
    for text in [BACKEND, MULTIGET] {
        let before = read(text, compiled()).unwrap();
        let after = read(text, &policy).unwrap();
        assert_eq!(before.totals.empty_hits, 1);
        assert_eq!(after.totals.empty_hits, 0);
        assert_eq!(after.totals.misses, before.totals.misses + 1);
        assert_eq!(json!(before.observations), json!(after.observations));
    }
}

#[test]
fn status_table_matches_all_observed_opcodes_and_preserves_error_recovery() {
    let policy = compiled();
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
fn scope_changes_collisions_not_reply_opcode_evidence() {
    let trace = json!({
        "schema_version": 1, "kind":"memcached_binary_exchange_trace",
        "connections":[{"events":[
            {"type":"request","operation":"get","tag":7},
            {"type":"reply","operation":"noop","tag":7,"status":0},
            {"type":"request","operation":"noop","tag":7},
            {"type":"reply","operation":"noop","tag":7,"status":0},
            {"type":"reply","operation":"get","tag":7,"status":1}
        ]}]
    })
    .to_string();
    let policy = changed("scope: :operation_tag", "scope: :tag");
    for (rules, paired, ambiguous) in [(compiled(), 2, 0), (&policy, 0, 2)] {
        let report = read(&trace, rules).unwrap();
        let s = report.exchange_summary.unwrap();
        let row = &report.observations[0];
        assert_eq!(row.replies[0].request_index, None);
        assert_eq!(s.paired_replies, paired);
        assert_eq!(s.ambiguous_requests, ambiguous);
        assert_eq!(s.unmatched_replies + s.ambiguous_replies + paired, 3);
    }
}

#[test]
fn collision_policy_projects_the_prior_owner_only_when_requested() {
    let policy = changed("bind: :taint", "bind: :replace");
    let trace = json!({
        "schema_version": 1, "kind":"memcached_binary_exchange_trace",
        "connections":[{"events":[
            {"type":"request","operation":"get","tag":7},
            {"type":"request","operation":"get","tag":7},
            {"type":"reply","operation":"get","tag":7,"status":1}
        ]}]
    })
    .to_string();
    for (rules, prior) in [(compiled(), State::Ambiguous), (&policy, State::Pending)] {
        let report = read(&trace, rules).unwrap();
        let row = &report.observations[0];
        let requests = &row.exchange.as_ref().unwrap().requests;
        assert_eq!(requests[0].state, prior);
        assert_eq!(requests[1].state, State::Ambiguous);
        assert_eq!(row.replies[0].request_index, None);
    }
}

#[test]
fn unknown_operations_and_host_owned_fields_fail_at_binding() {
    for (old, new) in [
        (":noop,", ":nopp,"),
        (":getq,", ":readq,"),
        (":state.pending", ":state.waiting"),
        ("fence: :run", "fence: :all"),
        ("scope: :operation_tag", "scope: :session_peer"),
        ("bind: :taint", "bind: :ambiguous"),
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
    use crate::oracle::bank;
    bank(SOURCE, "count", super::Counts::apply);
    bank(SOURCE, "extra", super::Counts::apply);
    bank(SOURCE, "tally", super::ExchangeSummary::apply);
}

#[test]
fn projections_preserve_other_banks_and_distinguish_self_loops_from_no_update() {
    use super::{Counts, Decision, ExchangeSummary, State};
    let action: Decision = serde_json::from_value(json!({
        "count": "hits", "extra": "hits", "tally": "paired_replies", "next": "pending"
    }))
    .unwrap();
    let mut totals = Counts::default();
    let mut summary = ExchangeSummary::default();
    let mut state = State::Pending;
    assert!(totals.apply(action).project(&mut state));
    assert_eq!(state, State::Pending);
    assert_eq!((totals.hits, summary.paired_replies), (2, 0));
    summary.apply(action);
    assert_eq!((totals.hits, summary.paired_replies), (2, 1));
    assert!(!Decision::default().project(&mut state));
    assert_eq!(state, State::Pending);
}

#[test]
fn a_late_fence_cannot_rewrite_a_retired_request_or_unbind_its_replacement() {
    // Broaden the finish rule to exercise the host's ownership check independently of state.
    let policy = changed(
        ":finish, :getq, fence: :run",
        ":finish, :getq, fence: :run, next: :quiet_without_reply, bind: :release",
    );
    let text = json!({
        "schema_version":1, "kind":"memcached_binary_exchange_trace",
        "connections":[{"events":[
            {"type":"request","operation":"getq","tag":9},
            {"type":"reply","operation":"getq","tag":9,"status":0,"value_bytes":1},
            {"type":"request","operation":"noop","tag":7},
            {"type":"request","operation":"getq","tag":9},
            {"type":"reply","operation":"noop","tag":7,"status":0},
            {"type":"reply","operation":"getq","tag":9,"status":0,"value_bytes":2}
        ]}]
    })
    .to_string();
    for rules in [compiled(), &policy] {
        let report = read(&text, rules).unwrap();
        let row = &report.observations[0];
        let requests = &row.exchange.as_ref().unwrap().requests;
        assert_eq!(row.replies[2].request_index, Some(3));
        assert_eq!(requests[0].state, State::Replied);
        assert!(requests[0].boundary.is_none());
        assert_eq!(requests[2].reply_index, Some(5));
        let summary = report.exchange_summary.unwrap();
        assert_eq!(
            (summary.paired_replies, summary.quiet_without_reply),
            (3, 0)
        );
    }
}

#[test]
fn held_reply_is_not_overwritten_by_a_late_copy_or_new_request() {
    let held = changed(
        ":get, next: :replied, fence: :run, bind: :release",
        ":get, next: :replied, fence: :run, bind: :keep",
    );
    let trace = json!({
        "schema_version":1, "kind":"memcached_binary_exchange_trace",
        "connections":[{"events":[
            {"type":"request","operation":"get","tag":5},
            {"type":"reply","operation":"get","tag":5,"status":1},
            {"type":"reply","operation":"get","tag":5,"status":1},
            {"type":"request","operation":"get","tag":5},
            {"type":"reply","operation":"get","tag":5,"status":1}
        ]}]
    })
    .to_string();
    for (rules, paired, ambiguous) in [(compiled(), 2, 0), (&held, 1, 2)] {
        let r = read(&trace, rules).unwrap();
        let s = r.exchange_summary.unwrap();
        let e = r.observations[0].exchange.as_ref().unwrap();
        assert_eq!(e.requests[0].reply_index, Some(1));
        assert_eq!(e.requests[0].state, State::Replied);
        assert_eq!(s.paired_replies, paired);
        assert_eq!(e.ambiguous_reply_indexes.len(), ambiguous);
        assert_eq!(s.ambiguous_replies, ambiguous);
    }
}

#[test]
fn held_silence_preserves_the_boundary_and_blocks_a_later_reuse() {
    let policy = changed(
        ":getq, fence: :run, next: :quiet_without_reply, bind: :release",
        ":getq, fence: :run, next: :quiet_without_reply, bind: :keep",
    );
    let report = read(MULTIGET, &policy).unwrap();
    let e = report.observations[0].exchange.as_ref().unwrap();
    assert_eq!(e.requests[0].state, State::QuietWithoutReply);
    assert_eq!(e.requests[0].boundary.unwrap().reply_index, 5);
    assert_eq!(e.requests[4].state, State::Ambiguous);
    assert_eq!(e.ambiguous_reply_indexes, [8]);
    let s = report.exchange_summary.unwrap();
    assert_eq!((s.quiet_without_reply, s.ambiguous_replies), (2, 1));
}

#[test]
fn a_missing_identity_cannot_enable_a_default_or_be_overridden_by_an_event() {
    let missing = changed("|> on :identity, scope: :operation_tag", "");
    assert!(read(MULTIGET, &missing).is_err());
    let unbound = changed("next: :pending, bind: :replace", "next: :pending");
    assert!(read(MULTIGET, &unbound).is_err());
    assert!(read(BACKEND, &missing).unwrap().exchange_summary.is_none());
    for field in ["bind", "scope"] {
        let mut trace: serde_json::Value = serde_json::from_str(MULTIGET).unwrap();
        trace["connections"][0]["events"][0][field] = json!("tag");
        assert!(read(&trace.to_string(), compiled()).is_err());
    }
}

#[test]
fn retiring_a_binding_cannot_erase_a_later_owner_or_renumber_evidence() {
    use super::{Binding, BoundIndexes, Decision, Operation::Get, Scope::Tag};

    let decision = |bind| Decision {
        bind,
        ..Decision::default()
    };
    let mut keys = BoundIndexes::default();
    let mut rows = Vec::new();
    let put = |keys: &mut BoundIndexes, rows: &mut Vec<&'static str>, tag, name: &'static str| {
        keys.slot_open(Tag, tag, Get)
            .begin(
                decision(Binding::Replace),
                rows,
                || name,
                |_| panic!("not a taint"),
            )
            .unwrap()
    };
    let first = put(&mut keys, &mut rows, 7, "first");
    let other = put(&mut keys, &mut rows, 9, "other");
    let next = put(&mut keys, &mut rows, 7, "replacement");
    assert_eq!((first, other, next), (0, 1, 2));
    for bind in [Binding::Keep, Binding::Release] {
        let action = decision(bind);
        assert!(!keys.slot_open(Tag, 7, Get).resolve(first, action));
        assert!(!keys.slot_open(Tag, 9, Get).resolve(next, action));
        assert!(!keys.slot_open(Tag, 1, Get).resolve(first, action));
    }
    assert!(
        keys.slot_open(Tag, 7, Get)
            .resolve(next, decision(Binding::Keep))
    );
    assert_eq!(keys.slot_open(Tag, 7, Get).index(), Some(next));
    assert_eq!(keys.slot_open(Tag, 9, Get).index(), Some(other));
    let release = decision(Binding::Release);
    assert!(keys.slot_open(Tag, 7, Get).resolve(next, release));
    assert!(!keys.slot_open(Tag, 7, Get).resolve(next, release));
    assert_eq!(keys.slot_open(Tag, 7, Get).index(), None);
    assert_eq!(put(&mut keys, &mut rows, 7, "after"), 3);
    assert_eq!(rows, ["first", "other", "replacement", "after"]);
}

#[test]
fn a_rejected_binding_cannot_touch_either_row_or_change_the_owner() {
    use super::{Binding, BoundIndexes, Decision, Operation::Get, Scope::OperationTag};
    let mut map = BoundIndexes::default();
    let mut rows = vec!["unrelated"];
    let start = |bind| Decision {
        bind,
        ..Decision::default()
    };
    let slot = map.slot_open(OperationTag, 42, Get);
    assert_eq!(
        slot.begin(
            start(Binding::Replace),
            &mut rows,
            || "old",
            |_| unreachable!()
        ),
        Some(1)
    );
    for bind in [Binding::Keep, Binding::Release] {
        assert_eq!(
            map.slot_open(OperationTag, 42, Get).begin(
                start(bind),
                &mut rows,
                || panic!("rejected"),
                |_| panic!("tainted")
            ),
            None
        );
    }
    for bind in [Binding::Replace, Binding::Taint] {
        assert!(!map.slot_open(OperationTag, 42, Get).resolve(1, start(bind)));
    }
    let taint = start(Binding::Taint);
    assert_eq!(
        map.slot_open(OperationTag, 43, Get).begin(
            taint,
            &mut rows,
            || panic!("no prior"),
            |_| unreachable!()
        ),
        None
    );
    let mut wrong_rows = Vec::<&str>::new();
    assert_eq!(
        map.slot_open(OperationTag, 42, Get).begin(
            taint,
            &mut wrong_rows,
            || panic!("created"),
            |_| panic!("invalid owner")
        ),
        None
    );
    assert_eq!(map.slot_open(OperationTag, 42, Get).index(), Some(1));
    assert_eq!(rows, ["unrelated", "old"]);
    assert!(wrong_rows.is_empty());
    assert_eq!(
        map.slot_open(OperationTag, 42, Get).begin(
            taint,
            &mut rows,
            || "new",
            |old| *old = "ambiguous"
        ),
        Some(2)
    );
    assert_eq!(rows, ["unrelated", "ambiguous", "new"]);
    assert_eq!(map.slot_open(OperationTag, 42, Get).index(), Some(2));
}
