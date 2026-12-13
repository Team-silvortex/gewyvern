//! Public API only. A host may use its own counter instead of a Unix epoch.
use core::time::Duration;
use gewylang_contract::{BranchBuilder, RetryPolicy};
use gewylang_ir::{
    BranchMachine, BranchTimingCollector, EventTime, KeyedSequence, Progress, TimingCollector,
    TimingReport, Transactions, WindowProfile,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Tick(u64);

impl EventTime for Tick {
    const ORIGIN: Self = Self(0);

    fn checked_earlier(self, span: Duration) -> Option<Self> {
        self.0
            .checked_sub(span.as_nanos().try_into().ok()?)
            .map(Self)
    }

    fn checked_later(self, span: Duration) -> Option<Self> {
        self.0
            .checked_add(span.as_nanos().try_into().ok()?)
            .map(Self)
    }

    fn saturating_elapsed(self, earlier: Self) -> Duration {
        Duration::from_nanos(self.0.saturating_sub(earlier.0))
    }
}

fn measure<T: EventTime>(at: impl Fn(u64) -> T) -> [TimingReport; 2] {
    let phases = ["start", "end"];
    let mut timer = TimingCollector::with_event_time(10, Some(at(20)), &phases).unwrap();
    let mut seq = KeyedSequence::timed(&phases);
    seq.observe_timed(1, at(1), "start", &mut timer);
    seq.observe_timed(1, at(11), "end", &mut timer);
    seq.observe_timed(2, at(3), "start", &mut timer);
    seq.observe_timed(2, at(2), "end", &mut timer);
    seq.finish_timing(&mut timer);
    let mut tx = Transactions::new(RetryPolicy::Coalesce);
    for (key, start) in [(1, 2), (2, 9), (3, 10), (4, 21)] {
        assert_eq!(tx.request(key, at(start), ()), Progress::Pending);
    }
    assert!(tx.reply_timed(&1, at(13), &mut timer));
    tx.finish_timing(&mut timer);

    let mut plan = BranchBuilder::new("socket").unwrap();
    plan.partition(&["id"]).unwrap();
    plan.when("done", &phases).unwrap();
    let plan = plan.finish().unwrap();
    let machine = BranchMachine::new(&plan);
    let mut matcher = machine.matcher();
    let input = [("start", 1, 1), ("start", 2, 4), ("end", 2, 14)];
    let outcome = input
        .iter()
        .enumerate()
        .find_map(|(i, &(phase, id, t))| {
            matcher.observe_with_fields((), at(t), [(i, phase)], |_, _| Some(id))
        })
        .unwrap();
    let mut branches = BranchTimingCollector::with_event_time(&plan, 10, Some(at(20))).unwrap();
    matcher.finish_timings(&mut branches, &[outcome], |i| {
        Some((input[i].0, at(input[i].2)))
    });
    [timer.finish(), branches.finish()]
}

#[test]
fn host_clock_preserves_evidence_deadlines_and_distributions() {
    let reports = measure(|ms| Tick(ms * 1_000_000));
    assert_eq!(reports, measure(Duration::from_millis));
    #[cfg(feature = "std")]
    assert_eq!(
        reports,
        measure(|ms| std::time::UNIX_EPOCH + Duration::from_millis(ms))
    );
    let [series, branches] = reports;
    assert!(series.valid() && branches.valid());
    assert_eq!(
        (series.completed, series.late, series.invalid_clock),
        (2, 1, 1)
    );
    assert_eq!((series.timed_out, series.pending), (1, 2));
    assert_eq!(
        (branches.completed, branches.late, branches.timed_out),
        (1, 0, 1)
    );
    assert_eq!(branches.branches.unwrap().waits["start"].timed_out, 1);
}

#[test]
fn counter_edges_do_not_wrap_or_create_unrepresentable_samples() {
    let profile = WindowProfile {
        id: "ticks".into(),
        duration_ms: 2,
        lateness_ms: 1,
    };
    let early = profile.at(Tick(1));
    assert_eq!(early.start, Tick(0));
    assert_eq!(early.cutoff, Tick(1_000_001));
    let late = profile.at(Tick(u64::MAX));
    assert_eq!(late.start, Tick(u64::MAX - 2_000_000));
    assert_eq!(late.cutoff, late.end);
    let mut timer = TimingCollector::<Tick>::with_event_time(1, None, &["a", "b"]).unwrap();
    timer.complete(&[Tick(0), Tick(u64::MAX)]);
    timer.complete(&[Tick(u64::MAX), Tick(0)]);
    let report = timer.finish();
    assert!(report.valid());
    assert_eq!(
        (report.invalid_clock, report.completed, report.total),
        (2, 0, None)
    );
}
