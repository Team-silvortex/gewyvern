//! Replay real envelopes and the bands clients exported, not invented health readings.
use super::super::timeline::ClockBounds;
use super::{Value, json, sessions};

fn span(record: &Value) -> Option<(u64, u64)> {
    let times = record["span_ms"].as_array()?;
    // The evidence omits Unix timestamps. Translation by a common epoch
    // preserves both distances and relations, including for negative offsets.
    let time = |i: usize| (1_800_000_000_000i64 + times[i].as_i64().unwrap()) as u64;
    Some((time(0), time(1)))
}

fn unclocked(case: &Value) -> Value {
    let mut pair = sessions::input();
    pair["same_session"] = json!(false);
    for (side, key) in [("left", "a"), ("right", "b")] {
        let record = &case[key];
        let session = record["session"].as_str().unwrap_or("observed");
        if record.is_null() || session != "observed" {
            let failure = if record.is_null() {
                "unavailable"
            } else {
                session
            };
            pair[side] = json!({"runtime_id":"dns", "failure":failure});
            continue;
        }
        let authority = format!("daemon-{}", key.repeat(32));
        pair[side]["runtime_id"] = json!("dns");
        pair[side]["expected_revision"] = json!(1);
        let response = &mut pair[side]["response"];
        response["cursor"]["runtime_id"] = json!("dns");
        response["cursor"]["revision"] = json!(1);
        response["cursor"]["authority"] = json!(authority);
        let o = &mut response["publication"]["observation"];
        o["state"] = json!("running");
        o["final_accounted"] = json!(false);
        o["incomplete"] = json!(record["userspace_dropped"] != 0);
        o["kernel"]["matched"] = json!(record["matched"].to_string());
        o["received"] = o["kernel"]["matched"].clone();
        for counter in ["retained", "userspace_dropped"] {
            o[counter] = json!(record[counter].to_string());
        }
        let range = span(record);
        o["facts"] = json!({"count":record["window"],
            "first_ms":range.map(|s|s.0), "last_ms":range.map(|s|s.1)});
    }
    serde_json::to_value(sessions::evaluate(pair)).unwrap()
}

#[test]
fn real_windows_preserve_gaps_and_both_readers_conditional_relations() {
    let evidence: Value = serde_json::from_str(include_str!(
        "../../../../../project/status/evidence/leserpent_collector_timeline_20261227.json"
    ))
    .unwrap();
    let trials = evidence["trials"].as_array().unwrap();
    let probes = evidence["render_probe"]["trials"].as_array().unwrap();
    let visits = evidence["harness_probe"]["trials"].as_array().unwrap();
    for trial in trials.iter().chain(probes).chain(visits) {
        for case in trial["cases"].as_array().unwrap() {
            let references = case["references"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|r| ["collector", "wall"].map(|field| interval(&r[field])));
            check_case(case, references);
        }
    }
}

fn interval(v: &Value) -> [i64; 2] {
    serde_json::from_value(v.clone()).unwrap()
}

#[test]
fn ubuntu_and_cloud_live_reads_preserve_source_failures_and_clock_direction() {
    let evidence: Value = serde_json::from_str(include_str!(
        "../../../../../project/status/evidence/leserpent_independent_pair_20261230.json"
    ))
    .unwrap();
    let controls = evidence["clock_controls"].as_object().unwrap();
    for control in controls.values() {
        let [u0, u1] = interval(&control["u"]);
        let [c0, c1] = interval(&control["c"]);
        assert!(u0 <= u1 && c0 <= c1);
        assert_eq!(
            interval(&control["cloud_minus_ubuntu_ms"]),
            [c0 - u1, c1 - u0]
        );
    }
    for case in evidence["cases"].as_array().unwrap() {
        // The independent control always measured Cloud minus Ubuntu.
        // The product displays right minus left, even after exchanging the peers.
        let references = case["controls"].as_array().unwrap().iter().map(|id| {
            let [lo, hi] = interval(&controls[id.as_str().unwrap()]["cloud_minus_ubuntu_ms"]);
            match case["a"]["source"].as_str().unwrap() {
                "U" => [lo, hi],
                "C" => [-hi, -lo],
                _ => panic!("unknown source"),
            }
        });
        check_case(case, references);
    }
}

fn check_case(case: &Value, references: impl Iterator<Item = [i64; 2]>) {
    let result = unclocked(case);
    assert_eq!(result["assessment"], "gaps");
    for (side, key) in [("left", "a"), ("right", "b")] {
        if let Some(session) = case[key].get("session") {
            assert_eq!(result[side]["session"], *session, "{}", case["case"]);
            assert_eq!(
                result[side]["status"], case[key]["status"],
                "{}",
                case["case"]
            );
            if session != "observed" {
                assert!(result[side]["capture"].is_null() && result[side]["binding"].is_null());
                assert_eq!(result[side]["authority"], "");
            }
        }
    }
    let t = &result["timeline"];
    assert_eq!(t["causality"], "not_established");
    for field in [
        "reported",
        "overlap_ms",
        "separation_ms",
        "left_gap",
        "right_gap",
    ] {
        assert_eq!(t[field], case[field], "{} {field}", case["case"]);
    }
    assert!(t["clock_b_minus_a_ms"].is_null());
    if !t["left_gap"].is_null() || !t["right_gap"].is_null() {
        assert_eq!(t["aligned"], "unavailable");
        assert_eq!(t["aligned"], case["aligned"]);
        assert!(case["cli"].is_null() && case["hub"].is_null());
        // A separate lab clock measurement cannot fill a missing client read.
        return;
    }
    assert_eq!(t["aligned"], "unknown_clock");
    let references: Vec<_> = references.collect();
    assert!(!references.is_empty());
    for read in [&case["cli"], &case["hub"]] {
        let band = ClockBounds::new(
            read["band"][0].as_i64().unwrap(),
            read["band"][1].as_i64().unwrap(),
            read["elapsed_ms"].as_u64().unwrap(),
        );
        assert!(band.read_elapsed_ms <= 8000);
        assert_eq!(json!(band.direction), read["direction"]);
        let aligned = band.relation(span(&case["a"]).unwrap(), span(&case["b"]).unwrap());
        // A wider read can be ambiguous even when the same two generations
        // were conclusive for the other reader. Earlier trials stored one label.
        let expected = read.get("aligned").unwrap_or(&case["aligned"]);
        assert_eq!(json!(aligned), *expected, "{}", case["case"]);
        for &[low, high] in &references {
            assert!(
                band.min <= low && low <= high && high <= band.max,
                "{}",
                case["case"]
            );
        }
    }
}
