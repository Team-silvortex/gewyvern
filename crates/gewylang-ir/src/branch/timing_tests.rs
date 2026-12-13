use super::{BranchMachine, BranchTimingCollector, tests::plan};
use crate::timing::SAMPLE_BUDGET;
use crate::{DefaultEventTime, EventTime};
use core::time::Duration;

fn ms(n: u64) -> DefaultEventTime {
    DefaultEventTime::ORIGIN + Duration::from_millis(n)
}

fn observe(
    machine: &BranchMachine<'_>,
    timer: &mut BranchTimingCollector<'_>,
    input: &[(&str, u64)],
) {
    let mut m = machine.matcher();
    let outcome = input
        .iter()
        .enumerate()
        .find_map(|(i, &(phase, t))| m.observe((), ms(t), [(i, phase)]));
    m.finish_timing(timer, outcome.as_ref(), |i| {
        Some((input[i].0, ms(input[i].1)))
    });
}

#[test]
fn terminal_distributions_only_include_edges_that_were_observed() {
    let plan = plan();
    let machine = BranchMachine::new(&plan);
    let mut timer = BranchTimingCollector::new(&plan, 100, Some(ms(500))).unwrap();
    for n in 1..=100 {
        observe(
            &machine,
            &mut timer,
            &[("ask", 0), ("accept", n), ("done", n + 1)],
        );
    }
    observe(
        &machine,
        &mut timer,
        &[("ask", 0), ("wait", 1), ("accept", 3), ("done", 9)],
    );
    observe(
        &machine,
        &mut timer,
        &[("ask", 0), ("reject", 300), ("accept", 320), ("done", 400)],
    );
    let r = timer.finish();
    assert!(r.valid());
    assert_eq!((r.completed, r.late, r.timed_out), (102, 2, 0));
    assert!(r.total.is_none() && r.transitions.is_empty());
    let branches = r.branches.unwrap();
    let ok = &branches.terminals["ok"];
    let no = &branches.terminals["no"];
    assert_eq!((ok.observed, ok.completed, ok.late), (101, 101, 1));
    assert_eq!((no.completed, no.late), (1, 1));
    assert_eq!(no.total.as_ref().unwrap().min_ns, 300_000_000);
    assert_eq!(ok.total.as_ref().unwrap().max_ns, 101_000_000);
    let edge = |from, to| {
        ok.transitions
            .iter()
            .find(|e| e.from == from && e.to == to)
            .unwrap()
            .elapsed
            .as_ref()
            .unwrap()
    };
    let direct = edge("ask", "accept");
    assert_eq!(
        (direct.samples, direct.p50_ns, direct.p95_ns, direct.p99_ns),
        (100, 50_000_000, 95_000_000, 99_000_000)
    );
    assert_eq!(edge("ask", "wait").samples, 1);
    assert_eq!(edge("wait", "accept").max_ns, 2_000_000);
    assert_eq!(edge("accept", "done").samples, 101);
}

#[test]
fn unresolved_prefix_is_counted_once_at_the_deadline_not_the_later_snapshot() {
    let plan = plan();
    let machine = BranchMachine::new(&plan);
    let mut timer = BranchTimingCollector::new(&plan, 10, Some(ms(100))).unwrap();
    observe(&machine, &mut timer, &[("ask", 90)]);
    observe(
        &machine,
        &mut timer,
        &[("ask", 40), ("wait", 45), ("accept", 51)],
    );
    observe(&machine, &mut timer, &[("ask", 40), ("accept", 50)]);
    observe(
        &machine,
        &mut timer,
        &[("ask", 40), ("accept", 45), ("done", 51)],
    );
    let report = timer.finish();
    assert!(report.valid());
    assert_eq!(
        (
            report.completed,
            report.late,
            report.pending,
            report.timed_out
        ),
        (1, 1, 1, 2)
    );
    let b = report.branches.as_ref().unwrap();
    assert_eq!(b.waits["ask"].pending, 1);
    assert_eq!(b.waits["wait"].candidates, ["no", "ok"]);
    assert_eq!(b.waits["wait"].timed_out, 1);
    assert_eq!(b.waits["accept"].candidates, ["ok"]);
    assert_eq!(b.terminals["ok"].timed_out, 1);
    assert_eq!(b.terminals["no"].timed_out, 0);
    let mut bad = report.clone();
    bad.branches
        .as_mut()
        .unwrap()
        .waits
        .get_mut("wait")
        .unwrap()
        .candidates
        .pop();
    assert!(!bad.valid());
    let mut open = BranchTimingCollector::new(&plan, 10, None).unwrap();
    observe(&machine, &mut open, &[("ask", 1), ("accept", 2)]);
    assert_eq!(open.finish().branches.unwrap().terminals["ok"].pending, 1);
}

#[test]
fn keys_ambiguity_and_invalid_clocks_never_manufacture_timeouts() {
    let plan = plan();
    let machine = BranchMachine::new(&plan);
    let mut timer = BranchTimingCollector::new(&plan, 10, Some(ms(100))).unwrap();
    let mut m = machine.matcher();
    assert_eq!(m.observe(1, ms(10), [(0, "ask")]), None);
    assert_eq!(m.observe(2, ms(20), [(1, "ask")]), None);
    assert_eq!(m.observe(1, ms(9), [(2, "reject")]), None);
    m.finish_timing(&mut timer, None, |i| Some(("ask", ms([10, 20][i]))));
    let mut m = machine.matcher();
    m.observe(1, ms(1), [(0, "ask")]);
    m.observe(1, ms(2), [(1, "accept"), (2, "reject")]);
    m.finish_timing(&mut timer, None, |_| panic!("ambiguous path has no sample"));
    let mut m = machine.matcher();
    m.observe(1, ms(1), [(0, "ask")]);
    m.observe(2, ms(2), [(1, "ask")]);
    let winner = m.observe(2, ms(3), [(2, "reject")]);
    m.finish_timing(&mut timer, winner.as_ref(), |i| {
        Some((["ask", "ask", "reject"][i], ms(i as u64 + 1)))
    });
    // A flow can match in fact order while its timestamps run backwards.
    let mut m = machine.matcher();
    m.observe((), (), [(0, "ask")]);
    let outcome = m.observe((), (), [(1, "reject")]);
    m.finish_timing(&mut timer, outcome.as_ref(), |i| {
        Some((["ask", "reject"][i], ms([10, 9][i])))
    });
    let r = timer.finish();
    assert!(r.valid());
    assert_eq!(
        (r.timed_out, r.completed, r.invalid_clock, r.ambiguous),
        (1, 1, 2, 1)
    );
    let no = &r.branches.unwrap().terminals["no"];
    assert_eq!((no.observed, no.completed, no.invalid_clock), (2, 1, 1));
}

#[test]
fn raw_budget_is_shared_by_all_terminals_and_never_publishes_prefix_ranks() {
    let plan = plan();
    let machine = BranchMachine::new(&plan);
    let mut timer = BranchTimingCollector::new(&plan, 10, None).unwrap();
    for _ in 0..SAMPLE_BUDGET / 2 {
        observe(&machine, &mut timer, &[("ask", 0), ("reject", 1)]);
    }
    observe(
        &machine,
        &mut timer,
        &[("ask", 0), ("accept", 1), ("done", 10)],
    );
    let r = timer.finish();
    assert!(r.valid() && r.truncated);
    assert_eq!(r.completed, SAMPLE_BUDGET / 2 + 1);
    assert!(
        r.branches
            .unwrap()
            .terminals
            .values()
            .all(|t| t.total.is_none() && t.transitions.is_empty())
    );
}
