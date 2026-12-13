use super::*;
use crate::{ReplyPair, timing::SAMPLE_BUDGET};
use gewylang_contract::{Completion, RetryPolicy};

fn rules() -> TransactionReplies<u8> {
    limits(None, None)
}

fn limits(timeout_ms: Option<u64>, max_rounds: Option<u64>) -> TransactionReplies<u8> {
    configured(timeout_ms, max_rounds, false)
}

fn configured(
    timeout_ms: Option<u64>,
    max_rounds: Option<u64>,
    assertions: bool,
) -> TransactionReplies<u8> {
    let Completion::Transaction(mut plan) =
        Completion::parse("transaction", &["ambiguous"]).unwrap()
    else {
        panic!("expected transaction")
    };
    plan.add_reply("step", "again", "consume").unwrap();
    plan.add_reply("step", "done", "complete").unwrap();
    plan.set_follow_with_limits("step", "again", "step", "ref", timeout_ms, max_rounds)
        .unwrap();
    if assertions {
        plan.assert_terminals(&["done"]).unwrap();
        plan.assert_path(&["again", "done"]).unwrap();
        plan.assert_latency(Some(4), Some(2), Some(2)).unwrap();
    }
    TransactionReplies::bind(
        Some(&plan),
        [
            ReplyPair {
                request: ("step", 1),
                reply: ("again", 2),
                selectable: false,
            },
            ReplyPair {
                request: ("step", 1),
                reply: ("done", 3),
                selectable: true,
            },
        ],
    )
    .unwrap()
}

fn chain(
    rules: &TransactionReplies<u8>,
    timer: &mut TimingCollector<Duration>,
    times: [Duration; 4],
) {
    let [start, offered, next, end] = times;
    let mut flow = rules.rounds(RetryPolicy::Ambiguous);
    let tag = |round_id| {
        Some(RoundMarker {
            scope: (),
            round_id,
            value: &[7],
        })
    };
    assert_eq!(flow.request(1, start, 1, (), None), Progress::Pending);
    assert_eq!(flow.resolve(&1, offered, 2, tag(1), Some(timer)), None);
    assert_eq!(flow.request(2, next, 1, (), tag(2)), Progress::Pending);
    assert_eq!(flow.resolve(&2, end, 3, None, Some(timer)), Some(()));
    flow.finish_timing(timer);
}

#[test]
fn assertions_distinguish_a_shared_reply_name_by_its_request() {
    let Completion::Transaction(mut plan) =
        Completion::parse("transaction", &["ambiguous"]).unwrap()
    else {
        panic!("expected transaction")
    };
    plan.add_reply("begin", "ok", "consume").unwrap();
    plan.add_reply("finish", "ok", "complete").unwrap();
    plan.set_follow("begin", "ok", "finish", "ref").unwrap();
    assert!(plan.assert_terminals(&["ok", "ok"]).is_err());
    assert!(plan.assert_path(&["ok", "ok", "ok"]).is_err());
    assert!(plan.follow().unwrap().assertions.is_none());
    plan.assert_terminals(&["ok"]).unwrap();
    plan.assert_path(&["ok", "ok"]).unwrap();
    let rules = TransactionReplies::bind(
        Some(&plan),
        [
            ReplyPair {
                request: ("begin", 1),
                reply: ("ok", 3),
                selectable: false,
            },
            ReplyPair {
                request: ("finish", 2),
                reply: ("ok", 3),
                selectable: true,
            },
        ],
    )
    .unwrap();
    let ms = Duration::from_millis;
    let tag = |round_id| {
        Some(RoundMarker {
            scope: (),
            round_id,
            value: &[7],
        })
    };
    let mut timer = rules.timing(100, None).unwrap();
    let mut flow = rules.rounds(RetryPolicy::Ambiguous);
    assert_eq!(flow.request(1, ms(1), 1, (), None), Progress::Pending);
    assert_eq!(flow.resolve(&1, ms(2), 3, tag(1), Some(&mut timer)), None);
    assert_eq!(flow.request(2, ms(3), 2, (), tag(2)), Progress::Pending);
    assert_eq!(flow.resolve(&2, ms(4), 3, None, Some(&mut timer)), Some(()));
    flow.finish_timing(&mut timer);
    let t = timer.finish();
    assert!(t.valid(), "{t:?}");
    let a = t
        .replies
        .unwrap()
        .follow
        .unwrap()
        .chains
        .unwrap()
        .assertions
        .unwrap();
    assert_eq!(a.verdict, crate::AssertionVerdict::Pass);
    assert_eq!(a.expected_paths[0].matched, 1);
}

#[test]
fn assertions_compare_exact_clocks_and_keep_proven_failures_when_truncated() {
    use crate::AssertionVerdict::{Fail, Pass, Unknown};
    let rules = configured(Some(3), None, true);
    for (extra, truncate, expected) in [
        (0, false, Pass),
        (0, true, Unknown),
        (1, false, Fail),
        (1, true, Fail),
    ] {
        let mut timer = rules.timing(10, None).unwrap();
        chain(&rules, &mut timer, [0, 1, 2, 3].map(Duration::from_millis));
        chain(
            &rules,
            &mut timer,
            [0, 1_000_000, 3_000_000 + extra, 4_000_000 + extra].map(Duration::from_nanos),
        );
        if truncate {
            timer.truncate();
        }
        let t = timer.finish();
        assert!(t.valid(), "{t:?}");
        let c = t.replies.unwrap().follow.unwrap().chains.unwrap();
        assert_eq!(c.policy.unwrap().late, 1);
        let a = c.assertions.unwrap();
        assert_eq!(a.verdict, expected);
        assert_eq!((a.passed, a.failed), (2 - extra as usize, extra as usize));
        assert_eq!(a.expected_paths[0].matched, 2);
        for result in [a.total, a.wait, a.gap] {
            assert_eq!(result.unwrap().exceeded, extra as usize);
        }
    }
}

#[test]
fn deadlines_identify_the_first_wait_across_interleaved_flows() {
    use crate::ChainWait::{AwaitReply, AwaitRequest};
    let rules = limits(Some(50), None);
    let mut timer = rules.timing(100, None).unwrap();
    for times in [
        [0, 51, 60, 70], // still awaiting the first response
        [0, 50, 51, 70], // the first reply is exactly on the deadline
        [0, 40, 50, 70], // the next request is exactly on the deadline
        [0, 40, 45, 50], // on-time terminal
        [0, 15, 45, 51],
    ] {
        chain(&rules, &mut timer, times.map(Duration::from_millis));
    }
    let t = timer.finish();
    assert!(t.valid() && !t.frozen);
    assert_eq!((t.completed, t.late), (5, 0));
    let c = t.replies.unwrap().follow.unwrap().chains.unwrap();
    let p = c.policy.unwrap();
    assert_eq!(
        (c.completed, p.late, p.timed_out, p.over_limit),
        (5, 4, 0, 0)
    );
    let rows = p
        .attributions
        .iter()
        .map(|r| (r.round, r.phase, r.late, r.timed_out))
        .collect::<alloc::vec::Vec<_>>();
    assert_eq!(
        rows,
        [
            (1, AwaitReply, 1, 0),
            (2, AwaitRequest, 1, 0),
            (2, AwaitReply, 2, 0)
        ]
    );
}

#[test]
fn frozen_chain_deadlines_ignore_overlap_and_do_not_run_a_wall_clock() {
    use crate::ChainWait::{AwaitReply, AwaitRequest};
    let rules = limits(Some(50), Some(2));
    for (horizon, successor, conflict, cause) in [
        (None, true, false, None),
        (Some(50), false, false, None),
        (Some(51), false, false, Some(AwaitRequest)),
        (Some(51), true, false, Some(AwaitReply)),
        (Some(51), true, true, None),
    ] {
        let ms = Duration::from_millis;
        let mut timer = rules.timing(100, horizon.map(ms)).unwrap();
        let mut flow = rules.rounds(RetryPolicy::Ambiguous);
        let tag = |round_id| {
            Some(RoundMarker {
                scope: (),
                round_id,
                value: &[9],
            })
        };
        assert_eq!(flow.request(1, ms(0), 1, (), None), Progress::Pending);
        let _ = flow.resolve(&1, ms(20), 2, tag(1), Some(&mut timer));
        if successor {
            assert_eq!(flow.request(2, ms(40), 1, (), tag(2)), Progress::Pending);
        }
        if conflict {
            assert_eq!(flow.request(2, ms(45), 1, (), None), Progress::Pending);
        }
        flow.finish_timing(&mut timer);
        let t = timer.finish();
        assert!(t.valid());
        assert_eq!(t.timed_out, 0);
        let f = t.replies.unwrap().follow.unwrap();
        assert_eq!(f.linked, 0);
        let p = f.chains.unwrap().policy.unwrap();
        assert_eq!(p.pending, usize::from(!conflict && cause.is_none()));
        assert_eq!(p.timed_out, usize::from(cause.is_some()));
        assert_eq!(
            p.attributions.first().map(|a| (a.round, a.phase)),
            cause.map(|phase| (2, phase))
        );
    }
}

#[test]
fn chain_percentiles_measure_whole_paths_not_sums_of_ranks() {
    let rules = rules();
    let mut timer = rules.timing(10, None).unwrap();
    for i in 0..100 {
        // The gap gets longer exactly as the first round gets shorter.
        chain(
            &rules,
            &mut timer,
            [0, 100 - i, 100, 150].map(Duration::from_millis),
        );
    }
    let t = timer.finish();
    assert!(t.valid());
    let c = t.replies.unwrap().follow.unwrap().chains.unwrap();
    assert_eq!((c.completed, c.open, c.partial), (100, 0, 0));
    let gap = c.wait.unwrap();
    assert_eq!(
        (gap.samples, gap.min_ns, gap.p50_ns, gap.p95_ns, gap.p99_ns),
        (100, 0, 49_000_000, 94_000_000, 98_000_000)
    );
    let done = &c.terminals["done"];
    assert_eq!(done.wait_total.as_ref().unwrap(), &gap);
    let total = done.total.as_ref().unwrap();
    assert_eq!(
        (total.samples, total.min_ns, total.max_ns),
        (100, 150_000_000, 150_000_000)
    );
}

#[test]
fn chain_samples_yield_to_single_rounds_regardless_of_flow_order() {
    let rules = rules();
    let times = [0, 1, 2, 3].map(Duration::from_nanos);
    for (first, extra) in [(true, 0), (true, 1), (false, 1)] {
        let mut timer = rules.timing(10, None).unwrap();
        if first {
            chain(&rules, &mut timer, times);
        }
        // Two replies, one gap, one whole-chain duration and one wait sum.
        let mut flow = rules.rounds::<_, _, _, ()>(RetryPolicy::Ambiguous);
        for _ in 0..SAMPLE_BUDGET - 5 + extra {
            assert_eq!(flow.request(1, times[0], 1, (), None), Progress::Pending);
            let _ = flow.resolve(&1, times[1], 3, None, Some(&mut timer));
        }
        flow.finish_timing(&mut timer);
        if !first {
            chain(&rules, &mut timer, times);
        }
        let t = timer.finish();
        assert!(t.valid() && !t.truncated);
        let replies = t.replies.unwrap();
        assert_eq!(
            replies.terminals[1].total.as_ref().unwrap().samples,
            SAMPLE_BUDGET - 4 + extra
        );
        let f = replies.follow.unwrap();
        assert_eq!(f.truncated, extra != 0);
        let c = f.chains.unwrap();
        assert_eq!(c.completed, 1);
        let done = &c.terminals["done"];
        for dist in [&c.wait, &done.total, &done.wait_total] {
            assert_eq!(dist.is_some(), extra == 0);
        }
    }
}

#[test]
fn unrepresentable_chain_clock_never_wraps_into_a_small_latency() {
    let rules = rules();
    let mut timer = rules.timing(10, None).unwrap();
    let end = i64::MAX as u64;
    chain(
        &rules,
        &mut timer,
        [0, 1, end, end + 1].map(Duration::from_nanos),
    );
    let t = timer.finish();
    assert!(t.valid() && !t.truncated);
    let f = t.replies.unwrap().follow.unwrap();
    assert!(f.truncated);
    let c = f.chains.unwrap();
    assert_eq!(c.completed, 1);
    assert!(c.wait.is_none() && c.terminals["done"].total.is_none());
}
