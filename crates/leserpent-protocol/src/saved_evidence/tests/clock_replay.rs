//! Replay the normalized guest clock readings without a network or VM.
use super::{Value, json, sessions};

fn replay(case: &Value, read: &Value) -> Value {
    // Any common epoch yields the same answer, including for negative offsets.
    let absolute = |delta: &Value| 1_800_000_000_000i64 + delta.as_i64().unwrap();
    let mut pair = sessions::input();
    pair["elapsed_ms"] = read["elapsed_ms"].clone();
    for (side, key, index) in [("left", "a", 0usize), ("right", "b", 2)] {
        let Some(events) = case[key].as_array() else {
            pair[side] = json!({"runtime_id":key, "failure":"unavailable"});
            continue;
        };
        let publication = &mut pair[side]["response"]["publication"];
        if let Some(samples) = read["samples"].as_array() {
            publication["clock"] = json!({
                "first_ms":absolute(&samples[index]), "last_ms":absolute(&samples[index+1])
            });
        }
        let o = &mut publication["observation"];
        o["state"] = json!("running");
        o["final_accounted"] = json!(false);
        o["facts"] = json!({"count":events.len(), "first_ms":events.first().map(absolute),
            "last_ms":events.last().map(absolute)});
        if key == "b" {
            let total = case["b_retained"].as_u64().unwrap();
            let lost = u64::from(case["right_gap"] == "incomplete");
            o["retained"] = json!(total.to_string());
            o["received"] = json!(total.to_string());
            o["kernel"]["matched"] = json!((total + lost).to_string());
            o["kernel"]["ring_dropped"] = json!(lost.to_string());
            o["incomplete"] = json!(lost > 0);
        }
    }
    serde_json::to_value(sessions::evaluate(pair)).unwrap()
}

#[test]
fn guest_markers_reproduce_both_estimates_without_assuming_identical_precision() {
    let evidence: Value = serde_json::from_str(include_str!(
        "../../../../../project/status/evidence/leserpent_timeline_pair_20261227.json"
    ))
    .unwrap();
    let (mut pairs, mut calibrated, mut direction_diffs) = (0, 0, 0);
    for trial in evidence["trials"].as_array().unwrap() {
        let reference = &trial["reference_before_ms"];
        for case in trial["comparisons"].as_array().unwrap() {
            pairs += 1;
            let reads = case["reads"].as_array().unwrap();
            assert!(reads.is_empty() || reads.len() == 2);
            let mut directions = Vec::new();
            for read in if reads.is_empty() {
                &[Value::Null][..]
            } else {
                reads.as_slice()
            } {
                let result = replay(case, read);
                assert_eq!(result["assessment"], "gaps");
                let t = &result["timeline"];
                assert_eq!(t["causality"], "not_established");
                for field in [
                    "reported",
                    "overlap_ms",
                    "separation_ms",
                    "aligned",
                    "right_gap",
                ] {
                    assert_eq!(t[field], case[field], "{} {field}", case["case"]);
                }
                let band = &t["clock_b_minus_a_ms"];
                if read.is_null() {
                    assert!(band.is_null());
                    continue;
                }
                calibrated += 1;
                assert_eq!(band["min"], read["band"][0]);
                assert_eq!(band["max"], read["band"][1]);
                assert_eq!(band["read_elapsed_ms"], read["elapsed_ms"]);
                assert!(band["min"].as_i64().unwrap() <= reference[0].as_i64().unwrap());
                assert!(band["max"].as_i64().unwrap() >= reference[1].as_i64().unwrap());
                directions.push(band["direction"].clone());
            }
            if directions.len() == 2 && directions[0] != directions[1] {
                assert!(directions.iter().any(|d| d == "includes_zero"));
                direction_diffs += 1;
            }
        }
    }
    assert_eq!((pairs, calibrated, direction_diffs), (24, 24, 4));
}
