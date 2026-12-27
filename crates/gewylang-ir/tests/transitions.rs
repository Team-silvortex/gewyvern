use gewylang_ir::TransitionTable;

#[test]
fn prebound_guards_read_only_their_input_and_call_the_host_only_for_facts() {
    use TransitionGuard::*;
    use gewylang_ir::{TransitionGuard, TransitionInput};

    assert_ne!(TransitionInput::Command, TransitionInput::Observation(None));
    let mut calls = Vec::new();
    let mut test = |g: TransitionGuard<u8, u8, u8>| {
        g.matches(None, None, 2, false, |f| {
            calls.push(f);
            f == 5
        })
    };
    for guard in [State(0), Unless(1), Cause(3), Gap, Fact(4)] {
        assert!(!test(guard));
    }
    for guard in [Orphan, Missing, Cause(2), Fact(5)] {
        assert!(test(guard));
    }
    assert_eq!(calls, [4, 5]);
    assert!(
        !TransitionGuard::<u8, (), ()>::Missing
            .matches(Some(0), None, (), false, |_| panic!("not a fact"))
    );
}

#[test]
fn event_range_and_lazy_guard_priority() {
    let mut table = TransitionTable::default();
    table
        .insert(1, Some(0..=2), vec![1, 2], "specific")
        .unwrap();
    table.insert(1, Some(0..=20), vec![], "normal").unwrap();
    table.insert(1, None, vec![], "missing or other").unwrap();
    assert_eq!(table.select(2, Some(1), |_| true), None);
    assert_eq!(
        table.select(1, None, |_| panic!()),
        Some(&"missing or other")
    );
    assert_eq!(table.select(1, Some(0), |_| true), Some(&"specific"));
    assert_eq!(table.select(1, Some(2), |_| true), Some(&"specific"));
    assert_eq!(
        table.select(1, Some(2), |g| {
            assert_eq!(g, 1);
            false
        }),
        Some(&"normal")
    );
    assert_eq!(table.select(1, Some(20), |_| panic!()), Some(&"normal"));
    assert_eq!(
        table.select(1, Some(21), |_| panic!()),
        Some(&"missing or other")
    );
}

#[test]
fn reject_shadowed_and_invalid_rows_without_mutating_the_bound_table() {
    let mut table = TransitionTable::default();
    table.insert(1, Some(1..=10), vec![1, 2], true).unwrap();
    assert!(table.insert(1, Some(2..=3), vec![2, 1, 3], false).is_err());
    assert!(table.insert(1, None, vec![3, 3], false).is_err());
    assert!(table.insert(1, None, (0..15).collect(), false).is_err());
    assert!(
        table
            .insert(1, Some(std::ops::RangeInclusive::new(2, 1)), vec![], false)
            .is_err()
    );
    table.insert(1, None, vec![], false).unwrap();
    assert!(table.insert(1, Some(11..=11), vec![3], true).is_err());
    for i in 2..=127 {
        table.insert(i, None, vec![], true).unwrap();
    }
    assert!(table.insert(128, None, vec![], true).is_err());
    assert_eq!(table.select(1, Some(1), |_| true), Some(&true));
    assert_eq!(table.select(1, None, |_| true), Some(&false));
}

#[test]
fn raw_command_and_state_views_never_substitute_for_one_another() {
    use gewylang_ir::TransitionGuard::*;
    let mut table = TransitionTable::default();
    let id = u8::MAX;
    table.insert_command(id, "barrier").unwrap();
    assert!(table.insert_command(id, "not committed").is_err());
    table.insert(id, None, vec![Orphan], "absent").unwrap();
    table.insert(id, None, vec![Missing], "pending").unwrap();
    table.insert(id, None, vec![Gap], "uncertain").unwrap();
    table
        .insert(id, None, vec![Cause("cancel")], "cancelled")
        .unwrap();
    table
        .insert(id, Some(0..=0), vec![Unless("open")], "invalid")
        .unwrap();
    table
        .insert(
            id,
            Some(0..=0),
            vec![State("open"), Fact("complete")],
            "done",
        )
        .unwrap();
    table.insert(id, Some(0..=0), vec![], "empty").unwrap();
    table.insert(id, None, vec![], "observed").unwrap();

    assert_eq!(table.command(id), Some("barrier"));
    assert_eq!(table.command(id - 1), None);
    assert_eq!(table.raw(id, 0), Some("empty"));
    assert_eq!(table.raw(id, u64::MAX), Some("observed"));
    let step =
        |value, state, cause, gap| table.step(id, value, state, cause, gap, |k| k == "complete");
    assert_eq!(step(Some(0), None, "", false), Some("absent"));
    assert_eq!(step(None, Some("open"), "", false), Some("pending"));
    assert_eq!(step(Some(0), Some("open"), "", true), Some("uncertain"));
    assert_eq!(
        step(Some(0), Some("open"), "cancel", false),
        Some("cancelled")
    );
    assert_eq!(step(Some(0), Some("closed"), "", false), Some("invalid"));
    assert_eq!(step(Some(0), Some("open"), "", false), Some("done"));
    assert_eq!(step(Some(1), Some("open"), "", false), Some("observed"));
    assert_eq!(table.raw(id - 1, 0), None);
}

#[test]
fn missing_state_is_not_a_negative_state_and_command_slots_share_the_budget() {
    use gewylang_ir::TransitionGuard::{self, Unless};
    let mut table: TransitionTable<TransitionGuard<u8, (), ()>, _> = TransitionTable::default();
    table.insert(0, None, vec![Unless(1)], "not one").unwrap();
    assert_eq!(table.step(0, None, None, (), false, |_| true), None);
    assert_eq!(table.raw(0, 42), None);
    for event in 1..=127 {
        table.insert_command(event, "begin").unwrap();
    }
    assert!(table.insert_command(0, "last").is_err());
    assert!(table.insert(0, None, vec![], "fallback").is_err());
}

#[test]
fn compiled_selectors_match_optional_ranges_and_guard_sets() {
    let max = u64::MAX;
    let ranges = [
        None,
        Some(0..=max),
        Some(0..=0),
        Some(1..=5),
        Some(2..=4),
        Some(5..=max),
        Some(max..=max),
    ];
    let sets = [vec![], vec![0], vec![1], vec![1, 0], vec![0, 1]];
    let values = [
        None,
        Some(0),
        Some(1),
        Some(2),
        Some(4),
        Some(5),
        Some(6),
        Some(max - 1),
        Some(max),
    ];
    // All boundaries and gaps of these intervals are represented in values.
    let matches = |range: &Option<std::ops::RangeInclusive<u64>>,
                   guards: &[usize],
                   v: Option<u64>,
                   mask: usize| {
        range
            .as_ref()
            .is_none_or(|r| v.is_some_and(|n| r.contains(&n)))
            && guards.iter().all(|g| mask & (1 << g) != 0)
    };
    let selectors = || ranges.iter().flat_map(|r| sets.iter().map(move |g| (r, g)));
    for (a, ga) in selectors() {
        for (b, gb) in selectors() {
            let mut table = TransitionTable::default();
            table.insert(1, a.clone(), ga.clone(), 1).unwrap();
            let inserted = table.insert(1, b.clone(), gb.clone(), 2).is_ok();
            let mut reachable = false;
            for v in values {
                for mask in 0..4 {
                    let want = if matches(a, ga, v, mask) {
                        Some(1)
                    } else if matches(b, gb, v, mask) {
                        reachable = true;
                        Some(2)
                    } else {
                        None
                    };
                    assert_eq!(table.select(1, v, |g| mask & (1 << g) != 0).copied(), want);
                }
                if let Some(n) = v {
                    let raw = if ga.is_empty() && matches(a, ga, v, 0) {
                        Some(1)
                    } else if gb.is_empty() && matches(b, gb, v, 0) {
                        Some(2)
                    } else {
                        None
                    };
                    // A shadowed guarded selector can never mask a raw rule.
                    assert_eq!(table.raw(1, n), raw);
                }
            }
            assert_eq!(inserted, reachable, "{a:?} {ga:?} before {b:?} {gb:?}");
        }
    }
}
