use super::*;

const OUTCOMES: &str = "timing_summary.coverage.by_outcome";
const COUNTERS: &str = "timing_summary.coverage.nonzero_counters";

#[test]
fn coverage_maps_match_in_any_order_but_not_by_total_alone() {
    let mut input = raw(TIMING);
    input["incomplete"] = json!(true);
    input["connections"]
        .as_array_mut()
        .unwrap()
        .push(connection("missing_direction", json!([])));
    input["counters"]["admission_failures"] = json!(2);
    input["counters"]["invalid_packets"] = json!(5);

    // Keep both objects in reverse order on the wire, not sorted by Value.
    let text = input.to_string().replacen(
        '{',
        r#"{"timing_summary":{"coverage":{
            "nonzero_counters":{"invalid_packets":5,"admission_failures":2},
            "by_outcome":{"missing_direction":1,"framed":2}
        }},"#,
        1,
    );
    let check = diagnose(&text).unwrap().summary_check.unwrap();
    assert_eq!(check.checked_fields, [OUTCOMES, COUNTERS]);
    assert!(check.differing_fields.is_empty());

    for (field, split, path) in [
        (
            "by_outcome",
            json!({"framed":1,"missing_direction":2}),
            OUTCOMES,
        ),
        (
            "nonzero_counters",
            json!({"admission_failures":5,"invalid_packets":2}),
            COUNTERS,
        ),
        ("by_outcome", json!({"framed":2}), OUTCOMES),
        ("nonzero_counters", json!({"invalid_packets":5}), COUNTERS),
    ] {
        let mut changed = raw(&text);
        changed["timing_summary"]["coverage"][field] = split;
        let report = read(&changed);
        assert_eq!(
            report["summary_check"]["checked_fields"],
            json!([OUTCOMES, COUNTERS])
        );
        assert_eq!(report["summary_check"]["differing_fields"], json!([path]));
    }
}

#[test]
fn absent_empty_and_null_coverage_claims_are_distinct() {
    let mut input = raw(TIMING);
    input["connections"] = json!([]);
    input["timing_summary"] = json!({"coverage":{}});
    assert!(read(&input).get("summary_check").is_none());
    for (field, path) in [("by_outcome", OUTCOMES), ("nonzero_counters", COUNTERS)] {
        input["timing_summary"]["coverage"] = json!({(field):{}});
        let empty = read(&input);
        assert_eq!(empty["assessment"], "no_observations");
        assert_eq!(empty["summary_check"]["checked_fields"], json!([path]));
        assert_eq!(empty["summary_check"]["differing_fields"], json!([]));

        input["timing_summary"]["coverage"][field] = Value::Null;
        let null = read(&input);
        assert_eq!(null["assessment"], "gaps");
        assert_eq!(null["summary_check"]["checked_fields"], json!([path]));
        assert_eq!(null["summary_check"]["differing_fields"], json!([path]));
    }
}

#[test]
fn conflicting_coverage_maps_neither_leak_nor_change_retained_evidence() {
    let mut input = raw(TIMING);
    let mut expected = read(&input);
    expected["assessment"] = json!("gaps");
    for (claims, paths) in [
        (
            json!({"by_outcome":{"framed":2,"private-outcome":0}}),
            json!([OUTCOMES]),
        ),
        (
            json!({"nonzero_counters":{"missing_cookie":0}}),
            json!([COUNTERS]),
        ),
        (
            json!({"nonzero_counters":{"admission_failures":7}}),
            json!([COUNTERS]),
        ),
        (
            json!({
                "by_outcome":{"private-outcome":2},
                "nonzero_counters":{"private-counter":u64::MAX}
            }),
            json!([OUTCOMES, COUNTERS]),
        ),
    ] {
        input["timing_summary"] = json!({"coverage":claims});
        expected["summary_check"] = json!({"checked_fields":paths,"differing_fields":paths});
        // Only the verdict and static paths may differ, not even the loss bit.
        assert_eq!(read(&input), expected);
    }
}

#[test]
fn coverage_claims_require_bounded_objects_with_unique_keys_and_u64_counts() {
    for field in ["by_outcome", "nonzero_counters"] {
        let mut input = raw(TIMING);
        input["timing_summary"] = json!({"coverage":{}});
        let mut counts = json!({("a".repeat(64)):u64::MAX});
        for i in 1..64 {
            counts[i.to_string()] = json!(i);
        }
        input["timing_summary"]["coverage"][field] = counts.clone();
        assert_eq!(read(&input)["assessment"], "gaps");
        counts["extra"] = json!(1);
        for bad in [
            counts,
            json!({("a".repeat(65)):1}),
            json!([]),
            json!({"a":-1}),
            json!({"a":1.5}),
            json!({"a":"1"}),
            json!({"a":null}),
            json!({"a":{}}),
        ] {
            input["timing_summary"]["coverage"][field] = bad;
            assert_eq!(
                diagnose(&input.to_string()).unwrap_err(),
                InputError::InvalidReport
            );
        }
        // A Value round trip would collapse these two spellings of the same key.
        let duplicate = r#"{"timing_summary":{"coverage":{"FIELD":{"a":1,"\u0061":1}}},"#;
        let text = TIMING.replacen('{', &duplicate.replace("FIELD", field), 1);
        assert_eq!(diagnose(&text).unwrap_err(), InputError::InvalidReport);
    }
}
