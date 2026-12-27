use super::{Value, args, compare, json, sessions};

fn timeline(input: Value) -> Value {
    let report = serde_json::to_value(sessions::evaluate(input)).unwrap();
    assert_eq!(report["timeline"]["causality"], "not_established");
    report["timeline"].clone()
}

fn running(b_skew: i64, b_delay: i64, elapsed: u64) -> Value {
    let mut pair = sessions::input();
    pair["elapsed_ms"] = json!(elapsed);
    for (side, skew, shift) in [("left", 0, 0), ("right", b_skew, b_skew + b_delay)] {
        let read = &mut pair[side]["response"]["publication"];
        let t = 1797163210000i64 + skew;
        read["clock"] = json!({"first_ms":t, "last_ms":t+4});
        let o = &mut read["observation"];
        o["state"] = json!("running");
        o["final_accounted"] = json!(false);
        for key in ["first_ms", "last_ms"] {
            o["facts"][key] = json!(o["facts"][key].as_i64().unwrap() + shift);
        }
    }
    pair
}

#[test]
fn spans_are_not_clock_samples_or_proof_of_delivery() {
    let saved = serde_json::to_value(compare(&args()).unwrap()).unwrap();
    let t = &saved["timeline"];
    assert_eq!(t["reported"], "overlap");
    assert_eq!(t["overlap_ms"], 19);
    assert!(t["separation_ms"].is_null() && t["clock_b_minus_a_ms"].is_null());
    assert_eq!(t["aligned"], "unknown_clock");
    assert_eq!(t["causality"], "not_established");
    assert_eq!(*t, timeline(sessions::input()));
}

#[test]
fn signed_offset_is_independent_of_workload_delay_and_cannot_upgrade_unconfirmed() {
    for skew in [-4000, 4000] {
        let pair = running(skew, 0, 10);
        let result = serde_json::to_value(sessions::evaluate(pair.clone())).unwrap();
        assert_eq!(result["assessment"], "gaps");
        let t = timeline(pair);
        assert_eq!(
            t["reported"],
            if skew > 0 { "a_before_b" } else { "b_before_a" }
        );
        assert_eq!(t["aligned"], "overlap");
        let band = &t["clock_b_minus_a_ms"];
        assert_eq!(band["min"], skew - 8);
        assert_eq!(band["read_elapsed_ms"], 10);
        assert_eq!(band["max"], skew + 8);
        assert_eq!(
            band["direction"],
            if skew > 0 { "b_ahead" } else { "b_behind" }
        );
        let changed = timeline(running(skew, -skew, 10));
        assert_eq!(changed["clock_b_minus_a_ms"], *band);
        assert_eq!(changed["reported"], "overlap");
        assert_eq!(
            changed["aligned"],
            if skew > 0 { "b_before_a" } else { "a_before_b" }
        );
    }
}

#[test]
fn touching_endpoints_and_uncertainty_are_not_strict_order() {
    let t = timeline(running(0, 19, 10));
    assert_eq!(t["reported"], "overlap");
    assert_eq!(t["overlap_ms"], 0);
    assert_eq!(t["aligned"], "ambiguous");
    assert_eq!(t["clock_b_minus_a_ms"]["direction"], "includes_zero");
    let t = timeline(running(0, 20, 10));
    assert_eq!(t["separation_ms"], 1);
    assert_eq!(t["aligned"], "ambiguous");
    assert_eq!(timeline(running(0, 28, 10))["aligned"], "a_before_b");
    assert_eq!(timeline(running(0, -60, 10))["aligned"], "b_before_a");
}

#[test]
fn no_clock_guess_for_untrusted_or_impossible_sample_ranges() {
    for (path, value) in [
        ("/elapsed_ms", Value::Null),
        ("/elapsed_ms", json!(1)),
        ("/elapsed_ms", json!(99999)),
        ("/left/response/publication/clock", Value::Null),
        (
            "/left/response/publication/clock/first_ms",
            json!(1797163210005u64),
        ),
        ("/left/response/publication/clock/last_ms", json!(u64::MAX)),
        (
            "/left/response/publication/clock",
            json!({"first_ms":1,"last_ms":2}),
        ),
    ] {
        let mut pair = running(42, 0, 10);
        *pair.pointer_mut(path).unwrap() = value;
        let t = timeline(pair);
        assert_eq!(t["aligned"], "unknown_clock", "{path}");
        assert!(t["clock_b_minus_a_ms"].is_null());
        assert_eq!(t["reported"], "a_before_b");
    }
}

#[test]
fn missing_empty_expired_and_lossy_sides_never_yield_an_aligned_claim() {
    let mut pair = running(0, 0, 10);
    pair["right"]["response"]["publication"]["observation"]["facts"] =
        json!({"count":0,"first_ms":null,"last_ms":null});
    let t = timeline(pair);
    assert_eq!(t["right_gap"], "empty_window");
    assert_eq!(t["reported"], "unavailable");
    assert_eq!(t["aligned"], "unavailable");
    let mut pair = running(0, 0, 10);
    pair["right"] = json!({"runtime_id":"b","failure":"unavailable"});
    let t = timeline(pair);
    assert_eq!(t["right_gap"], "no_capture");
    assert!(t["clock_b_minus_a_ms"].is_null());
    assert!(t["left_gap"].is_null());
    let mut pair = running(0, 0, 10);
    pair["since_ms"] = json!(1797163200136u64);
    let t = timeline(pair);
    assert_eq!(t["left_gap"], "before_cutoff");
    assert_eq!(t["reported"], "overlap");
    assert_eq!(t["aligned"], "unavailable");
    let mut pair = running(0, 0, 10);
    pair["left"]["response"]["publication"]["observation"]["incomplete"] = json!(true);
    let t = timeline(pair);
    assert_eq!(t["left_gap"], "incomplete");
    assert_eq!(t["aligned"], "unavailable");
}

#[test]
fn every_possible_shift_must_agree_including_points_and_negative_aligned_times() {
    use super::super::{ClockBounds, Relation};
    let spans: Vec<_> = (0..=6).flat_map(|a| (a..=6).map(move |b| (a, b))).collect();
    for &(a0, a1) in &spans {
        for &(b0, b1) in &spans {
            for min in -7..=7 {
                for max in min..=7 {
                    let observed = |shift: i64| {
                        if (a1 as i64) < b0 as i64 - shift {
                            Relation::ABeforeB
                        } else if (b1 as i64 - shift) < a0 as i64 {
                            Relation::BBeforeA
                        } else {
                            Relation::Overlap
                        }
                    };
                    let first = observed(min);
                    let expected = if (min..=max).all(|offset| observed(offset) == first) {
                        first
                    } else {
                        Relation::Ambiguous
                    };
                    let band = ClockBounds::new(min, max, 10);
                    assert_eq!(
                        band.relation((a0, a1), (b0, b1)),
                        expected,
                        "a={a0}..{a1} b={b0}..{b1} clock={min}..{max}"
                    );
                }
            }
        }
    }
}

#[test]
fn clocks_are_not_reused_for_changed_authorities_final_exports_or_duplicate_sources() {
    let mut changed = running(25, 0, 10);
    changed["right"]["response"]["cursor"]["authority"] = json!(format!("daemon-{:032x}", 9));
    let rejected = timeline(changed);
    assert_eq!(rejected["right_gap"], "no_capture");
    assert!(rejected["clock_b_minus_a_ms"].is_null());
    let mut final_capture = running(25, 0, 10);
    let obs = &mut final_capture["left"]["response"]["publication"]["observation"];
    obs["state"] = json!("stopped");
    obs["final_accounted"] = json!(true);
    let t = timeline(final_capture);
    assert!(t["clock_b_minus_a_ms"].is_null());
    assert_eq!(t["aligned"], "unknown_clock");
    let mut same = running(25, 0, 10);
    same["right"] = same["left"].clone();
    let t = timeline(same);
    assert_eq!(t["aligned"], "not_distinct");
    assert!(t["clock_b_minus_a_ms"].is_null());
}

#[test]
fn failed_and_status_only_observations_distinguish_gaps_from_no_traffic() {
    let mut failed = running(1000, 0, 10);
    let obs = &mut failed["left"]["response"]["publication"]["observation"];
    obs["state"] = json!("failed");
    obs["incomplete"] = json!(true);
    obs["final_accounted"] = json!(true);
    let t = timeline(failed);
    assert_eq!(t["left_gap"], "failed");
    assert_eq!(t["aligned"], "unavailable");
    assert_eq!(t["reported"], "a_before_b");
    let mut pair = compare(&args()).unwrap();
    pair.left.capture.as_mut().unwrap().facts = None;
    let status = super::super::Timeline::new(&pair.left, &pair.right, None);
    assert_eq!(status.left_gap, Some(super::super::Gap::StatusOnly));
    assert!(status.separation_ms.is_none() && status.overlap_ms.is_none());
}
