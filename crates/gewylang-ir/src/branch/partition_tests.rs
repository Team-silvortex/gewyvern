use super::*;
use crate::{DefaultEventTime, EventTime};
use alloc::string::ToString;
use core::time::Duration;
use gewylang_contract::{BranchBuilder, Completion};

fn plan() -> BranchPlan {
    let mut b = BranchBuilder::new("socket").unwrap();
    b.partition(&["stream", "id"]).unwrap();
    b.when("done", &["ask", "reply"]).unwrap();
    b.finish().unwrap()
}

#[test]
fn partition_contract_is_canonical_and_requires_one_unambiguous_start() {
    let label = plan().to_string();
    assert_eq!(label, "branch:socket:+id,stream:done=ask,reply");
    assert_eq!(Completion::from_label(&label).unwrap().to_string(), label);
    for bad in [
        "branch:flow:+id:done=a,b",
        "branch:socket:+id,id:done=a,b",
        "branch:socket:+id:+stream:done=a,b",
        "branch:socket:+stream,id:done=a,b",
        "branch:socket:+a,b,c,d,e:done=a,b",
        "branch:socket:+id:?a:done=a,b",
        "branch:socket:+id:done=a",
        "branch:socket:+id:~1-2=a:done=a,b",
        "branch:socket:+id:done=a,b:no=x,y",
    ] {
        assert!(Completion::from_label(bad).is_none(), "{bad}");
    }
}

#[test]
fn partition_tracks_composite_keys_clocks_and_guards_independently() {
    let mut b = BranchBuilder::new("socket").unwrap();
    b.partition(&["stream", "id"]).unwrap();
    b.when("ok", &["ask", "reply"]).unwrap();
    b.bind("ask", "size", "n").unwrap();
    b.compare("reply", "size", "eq", "n").unwrap();
    let p = b.finish().unwrap();
    let machine = BranchMachine::new(&p);
    let mut matcher = machine.matcher();
    let rows = [
        (1, "ask", 0, Some(1), 4),
        (1, "ask", 0, Some(2), 9),
        (1, "reply", 0, Some(1), 9),
        (2, "reply", 0, Some(1), 4),
        (1, "reply", 0, None, 4),
        (1, "reply", 0, Some(2), 9),
        (1, "ask", 0, Some(2), 7),
        (1, "reply", 0, Some(2), 7),
        (1, "ask", 3, Some(1), 4),
    ];
    let outcomes: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, &(k, phase, id, stream, size))| {
            matcher.observe_with_fields(k, i, [(i, phase)], |_, field| match field {
                "id" => Some(id),
                "stream" => stream,
                "size" => Some(size),
                _ => None,
            })
        })
        .collect();
    assert_eq!(outcomes.len(), 2);
    assert_eq!(outcomes[0].stages, [1, 5]);
    assert_eq!(outcomes[1].stages, [6, 7]);
    let at = |i| DefaultEventTime::ORIGIN + Duration::from_millis(i);
    let mut timer = BranchTimingCollector::new(&p, 5, Some(at(9))).unwrap();
    matcher.finish_timings(&mut timer, &outcomes, |i| Some((rows[i].1, at(i as u64))));
    let t = timer.finish();
    assert!(t.valid());
    assert_eq!((t.completed, t.timed_out, t.pending), (2, 1, 1));
    let stats = t.branches.unwrap();
    assert_eq!((stats.field_missing, stats.comparison_missed), (1, 1));
    let d = stats.terminals["ok"].total.as_ref().unwrap();
    assert_eq!((d.min_ns, d.max_ns), (1_000_000, 4_000_000));
}

#[test]
fn partition_capacity_stops_new_work_not_admitted_keys() {
    let p = plan();
    let machine = BranchMachine::new(&p);
    let mut matcher = machine.matcher();
    for i in 0..=MAX_KEYS {
        matcher.observe_with_fields((), i, [(i, "ask")], |_, _| Some(i as u64));
    }
    assert!(matcher.truncated());
    let results: Vec<_> = (0..=MAX_KEYS)
        .rev()
        .filter_map(|i| {
            matcher.observe_with_fields((), MAX_KEYS + 1, [(MAX_KEYS + 1 + i, "reply")], |_, _| {
                Some(i as u64)
            })
        })
        .collect();
    assert_eq!(results.len(), MAX_KEYS);
    assert!(results.iter().all(|o| o.stages[0] < MAX_KEYS));
    matcher.observe_with_fields((), 200, [(200, "ask")], |_, _| Some(0));
    assert!(
        matcher
            .observe_with_fields((), 201, [(201, "reply")], |_, _| Some(0))
            .is_none()
    );
    let mut timer = BranchTimingCollector::new(&p, 5, None).unwrap();
    matcher.finish_timings(&mut timer, &results, |i| {
        Some((
            if i < MAX_KEYS { "ask" } else { "reply" },
            DefaultEventTime::ORIGIN,
        ))
    });
    let report = timer.finish();
    assert!(report.truncated && report.valid());
    assert_eq!(report.completed, MAX_KEYS);
    assert!(report.branches.unwrap().terminals["done"].total.is_none());
}
