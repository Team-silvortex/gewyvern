use super::{BranchMachine, BranchTimingCollector};
use crate::{DefaultEventTime, EventTime};
use alloc::vec;
use core::time::Duration;
use gewylang_contract::BranchBuilder;

#[test]
fn optional_whole_blocks_and_disjoint_loops_share_one_bounded_trace() {
    let mut builder = BranchBuilder::new("flow").unwrap();
    builder.repeat(&["ask", "page"], 0, 2).unwrap();
    builder.repeat(&["tick"], 1, 3).unwrap();
    builder.optional("mark").unwrap();
    builder
        .when("done", &["start", "ask", "page", "mark", "tick", "end"])
        .unwrap();
    let plan = builder.finish().unwrap();
    assert!(!plan.required_on_every_path("page"));
    let machine = BranchMachine::new(&plan);
    for n in 0..=3 {
        for m in 0..=4 {
            for mark in [true, false] {
                let mut phases = vec!["start"];
                for _ in 0..n {
                    phases.extend(["ask", "page"]);
                }
                if mark {
                    phases.push("mark");
                }
                phases.extend(core::iter::repeat_n("tick", m));
                phases.push("end");
                let mut matcher = machine.matcher();
                let outcome = phases
                    .iter()
                    .enumerate()
                    .find_map(|(i, &p)| matcher.observe((), i, [(i, p)]));
                assert_eq!(
                    outcome.is_some(),
                    n <= 2 && (1..=3).contains(&m),
                    "{phases:?}"
                );
                if let Some(selected) = outcome {
                    assert!(selected.valid_trace(&phases));
                    assert_eq!(selected.repeats[0].iterations, n);
                    assert_eq!(selected.repeats[1].iterations, m);
                }
            }
        }
    }
}

#[test]
fn single_stage_loop_can_use_the_last_state_and_preserves_self_edge_samples() {
    let mut builder = BranchBuilder::new("flow").unwrap();
    builder.repeat(&["item"], 1, 63).unwrap();
    builder.when("done", &["item", "end"]).unwrap();
    let plan = builder.finish().unwrap();
    let machine = BranchMachine::new(&plan);
    assert_eq!(machine.states.len(), 65); // root + 64 observations
    let mut timer = BranchTimingCollector::new(&plan, 50, None).unwrap();
    let mut m = machine.matcher();
    for i in 0..63 {
        assert!(m.observe((), i, [(i, "item")]).is_none());
    }
    let outcome = m.observe((), 63, [(63, "end")]).unwrap();
    assert_eq!(outcome.repeats[0].iterations, 63);
    assert_eq!(outcome.stages.len(), 64);
    m.finish_timing(&mut timer, Some(&outcome), |i| {
        Some((
            if i == 63 { "end" } else { "item" },
            DefaultEventTime::ORIGIN + Duration::from_millis(i as u64),
        ))
    });
    let report = timer.finish();
    assert!(report.valid());
    let branches = report.branches.unwrap();
    let done = &branches.terminals["done"];
    assert_eq!((done.completed, done.late), (1, 1));
    let edge = done.transitions.iter().find(|e| e.from == e.to).unwrap();
    assert_eq!(edge.elapsed.as_ref().unwrap().samples, 62);
}

#[test]
fn rejecting_one_socket_does_not_restart_it_or_retire_the_other() {
    let mut builder = BranchBuilder::new("socket").unwrap();
    builder.repeat(&["ask", "page"], 1, 2).unwrap();
    builder.when("ok", &["ask", "page", "done"]).unwrap();
    builder.when("no", &["ask", "page", "denied"]).unwrap();
    let plan = builder.finish().unwrap();
    let machine = BranchMachine::new(&plan);
    let mut m = machine.matcher();
    let observations = [
        (1, "ask"),
        (2, "ask"),
        (1, "done"),
        (1, "ask"),
        (1, "page"),
        (1, "done"),
        (2, "page"),
        (2, "denied"),
    ];
    let result = observations
        .iter()
        .enumerate()
        .find_map(|(i, &(key, phase))| m.observe(key, i, [(i, phase)]))
        .unwrap();
    assert_eq!(result.stages, [1, 6, 7]);
    assert_eq!(result.terminal, "no");
    let mut timer = BranchTimingCollector::new(
        &plan,
        1,
        Some(DefaultEventTime::ORIGIN + Duration::from_secs(1)),
    )
    .unwrap();
    m.finish_timing(&mut timer, Some(&result), |i| {
        Some((observations[i].1, DefaultEventTime::ORIGIN))
    });
    let report = timer.finish();
    assert!(report.valid());
    assert_eq!(
        (report.completed, report.timed_out, report.ambiguous),
        (1, 0, 0)
    );
    assert_eq!(report.branches.unwrap().repeat_rejected, 1);
}

#[test]
fn simultaneous_continue_and_exit_are_ambiguous_not_declaration_order() {
    let mut builder = BranchBuilder::new("flow").unwrap();
    builder.repeat(&["step"], 1, 2).unwrap();
    builder.when("ok", &["step", "end"]).unwrap();
    let plan = builder.finish().unwrap();
    let machine = BranchMachine::new(&plan);
    for (a, b) in [("step", "end"), ("end", "step")] {
        let mut m = machine.matcher();
        m.observe((), 0, [(0, "step")]);
        assert!(m.observe((), 1, [(1, a), (2, b)]).is_none());
        assert!(m.observe((), 2, [(3, "end")]).is_none());
        let mut timer = BranchTimingCollector::new(&plan, 10, None).unwrap();
        m.finish_timing(&mut timer, None, |_| None);
        assert_eq!(timer.finish().ambiguous, 1);
    }
}
