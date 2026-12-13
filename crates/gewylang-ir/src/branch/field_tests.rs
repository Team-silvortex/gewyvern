use super::{BranchMachine, BranchTimingCollector};
use crate::{DefaultEventTime, EventTime};
use alloc::format;
use alloc::string::ToString;
use gewylang_contract::{BranchBuilder, Completion};

#[test]
fn predicates_are_evaluated_before_ties_and_missing_is_not_zero() {
    let mut b = BranchBuilder::new("socket").unwrap();
    b.when("same", &["ask", "equal"]).unwrap();
    b.when("other", &["ask", "different"]).unwrap();
    b.bind("ask", "id", "x").unwrap();
    b.compare("equal", "id", "eq", "x").unwrap();
    b.compare("different", "id", "ne", "x").unwrap();
    let p = b.finish().unwrap();
    let machine = BranchMachine::new(&p);
    for (value, terminal) in [(0, "same"), (1, "other")] {
        let mut m = machine.matcher();
        assert!(m.observe(1, 0, [(0, "ask")]).is_none());
        assert!(
            m.observe_with_fields(1, 1, [(1, "ask")], |_, _| Some(0))
                .is_none()
        );
        assert!(
            m.observe_with_fields(2, 2, [(2, "equal")], |_, _| Some(0))
                .is_none()
        );
        assert!(m.observe(1, 3, [(3, "different")]).is_none());
        let result = m
            .observe_with_fields(1, 4, [(4, "equal"), (5, "different")], |_, _| Some(value))
            .unwrap();
        assert_eq!(result.terminal, terminal);
        assert_eq!(result.stages, [1, 4 + value as usize]);
        let mut timer = BranchTimingCollector::new(&p, 1, None).unwrap();
        m.finish_timing(&mut timer, Some(&result), |i| {
            Some((
                if i == 1 {
                    "ask"
                } else if i == 4 {
                    "equal"
                } else {
                    "different"
                },
                DefaultEventTime::ORIGIN,
            ))
        });
        let timing = timer.finish();
        assert_eq!((timing.completed, timing.ambiguous), (1, 0));
        let branches = timing.branches.unwrap();
        assert_eq!((branches.field_missing, branches.comparison_missed), (2, 1));
    }
}

#[test]
fn guards_are_unsigned_and_conjunctive() {
    let values = [0, 1, u64::MAX];
    for op in ["eq", "ne", "lt", "le", "gt", "ge"] {
        let mut b = BranchBuilder::new("flow").unwrap();
        b.when("done", &["a", "b"]).unwrap();
        b.bind("a", "length", "first").unwrap();
        b.bind("a", "stream", "stream").unwrap();
        b.compare("b", "stream", "eq", "stream").unwrap();
        b.compare("b", "length", op, "first").unwrap();
        let p = b.finish().unwrap();
        let machine = BranchMachine::new(&p);
        for old in values {
            for current in values {
                let mut m = machine.matcher();
                m.observe_with_fields((), 0, [(0, "a")], |_, f| {
                    Some(if f == "stream" { 8 } else { old })
                });
                assert!(
                    m.observe_with_fields((), 1, [(1, "b")], |_, f| Some(if f == "stream" {
                        9
                    } else {
                        current
                    }))
                    .is_none()
                );
                let result = m.observe_with_fields((), 2, [(2, "b")], |_, f| {
                    Some(if f == "stream" { 8 } else { current })
                });
                let expected = match op {
                    "eq" => current == old,
                    "ne" => current != old,
                    "lt" => current < old,
                    "le" => current <= old,
                    "gt" => current > old,
                    _ => current >= old,
                };
                assert_eq!(result.is_some(), expected, "{current} {op} {old}");
            }
        }
    }
}

#[test]
fn loops_refresh_per_round_and_per_key_and_do_not_accept_stale_answers() {
    let mut b = BranchBuilder::new("socket").unwrap();
    b.repeat(&["request", "reply"], 2, 2).unwrap();
    b.when("done", &["request", "reply", "end"]).unwrap();
    b.bind("request", "id", "n").unwrap();
    b.compare("reply", "id", "eq", "n").unwrap();
    let p = b.finish().unwrap();
    let machine = BranchMachine::new(&p);
    let mut m = machine.matcher();
    let input = [
        (1, "request", 5),
        (2, "request", 6),
        (1, "reply", 6),
        (1, "reply", 5),
        (1, "request", 7),
        (1, "reply", 5),
        (1, "reply", 7),
        (1, "end", 0),
    ];
    let result = input
        .iter()
        .enumerate()
        .find_map(|(i, &(key, phase, value))| {
            m.observe_with_fields(key, i, [(i, phase)], |_, _| Some(value))
        })
        .unwrap();
    assert_eq!(result.stages, [0, 3, 4, 6, 7]);
    assert_eq!(result.repeats[0].iterations, 2);
}

#[test]
fn canonical_field_contract_limits_registers_and_rejects_unsafe_paths() {
    for label in [
        "branch:flow:@n=a,id:!a=id,eq,n:ok=a,b",
        "branch:flow:@n=b,id:!a=id,eq,n:ok=a,b",
        "branch:flow:@n=x,id:!b=id,eq,n:ok=a,b",
        "branch:flow:@n=a,id:!b=id,unknown,n:ok=a,b",
        "branch:flow:@n=a,id:!b=id,eq,missing:ok=a,b",
        "branch:flow:@n=a,id:!b=id,eq,n:left=a,x:right=b,y",
        "branch:flow:?a:@n=a,id:!b=id,eq,n:ok=a,b",
        "branch:flow:~1-2=a:@n=a,id:!b=id,eq,n:ok=a,b",
        "branch:flow:!b=id,eq,n:@n=a,id:ok=a,b",
        "branch:flow:@n=a,id:!b=id,eq,n:!b=id,ne,n:ok=a,b",
    ] {
        assert!(Completion::from_label(label).is_none(), "{label}");
    }
    let mut b = BranchBuilder::new("flow").unwrap();
    for i in 0..8 {
        let name = format!("v{i}");
        b.bind("a", "id", &name).unwrap();
        b.compare("b", "id", "eq", &name).unwrap();
        b.compare("c", "id", "eq", &name).unwrap();
    }
    assert!(b.bind("a", "id", "ninth").is_err());
    assert!(b.compare("b", "other", "eq", "v1").is_err());
    b.when("done", &["a", "b", "c"]).unwrap();
    let label = b.finish().unwrap().to_string();
    assert_eq!(Completion::from_label(&label).unwrap().to_string(), label);
}
