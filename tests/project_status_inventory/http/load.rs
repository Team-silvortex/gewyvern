//! Check the measurement accounting and actual coverage, not a machine-specific speed target.
use super::{Proof, READ_WINDOW, SPANS, report_hash};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn check_interval(row: &Value, requests: u64, attached: bool) {
    let elapsed = row["elapsed_ns"].as_u64().unwrap();
    assert_eq!(row["rps"], requests * 1_000_000_000 / elapsed);
    let mut cpu = 0;
    assert_eq!(row.get("cli").is_some(), attached);
    for process in ["client", "caddy", "cli"] {
        if let Some(stats) = row.get(process) {
            cpu += stats["cpu_ns"].as_u64().unwrap();
            for key in ["rss_start_kib", "rss_end_kib"] {
                assert!(stats[key].as_u64().unwrap() > 0);
            }
        }
    }
    assert_eq!(row["cpu_ns_per_request"], cpu / requests);
    let [p50, p95, p99] = ["p50_ns", "p95_ns", "p99_ns"].map(|key| row[key].as_u64().unwrap());
    assert!(0 < p50 && p50 <= p95 && p95 <= p99 && p99 <= elapsed);
}

const MEASURED: u64 = 8 * 32768;
const WARMUP: u64 = 8 * 512;

fn check_campaign(data: &Value) {
    let report = &data["report"];
    assert_eq!(report_hash(report.clone()), data["summary_sha256"]);
    assert_eq!(report["profile"], "release");
    assert_eq!(report["sockets"], 8);
    assert_eq!(report["warmup_per_socket"], 512);
    assert_eq!(report["measured_per_socket"], 32768);
    let rounds = report["rounds"].as_array().unwrap();
    assert_eq!(rounds.len(), 4);
    let mut positions = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    for round in rounds {
        let runs = round.as_array().unwrap();
        assert_eq!(runs.len(), 4);
        let mut modes = BTreeSet::new();
        let mut previous = None;
        for (position, run) in runs.iter().enumerate() {
            let mode = run["mode"].as_str().unwrap();
            assert!(modes.insert(mode));
            assert!(positions.insert((mode, position)));
            if let Some(prev) = previous.replace(mode) {
                assert!(pairs.insert((prev, mode)));
            }
            check_interval(run, MEASURED, mode != "off");
            let coverage = &run["coverage"];
            match mode {
                "off" => assert!(coverage.is_null()),
                "prefix" => assert_eq!(
                    coverage,
                    &json!({"exit":0,"outcomes":{"verified_prefix":8}})
                ),
                "bounded" => assert_eq!(
                    coverage,
                    &json!({"exit":3,"outcomes":{"limit_reached":8},"retained_samples":64})
                ),
                "rolling" => assert_eq!(
                    coverage,
                    &json!({"exit":0,"outcomes":{"framed":8},"retained_samples":64,"lifetime_completions":MEASURED+WARMUP})
                ),
                _ => panic!("unknown HTTP load mode: {mode}"),
            }
        }
    }
}

#[test]
fn balanced_http_load_counts_warmup_only_for_coverage() {
    let proof = Proof::new("load");
    let data = proof.get();
    check_campaign(&data["pilot"]);
    assert_eq!(
        data["report"]["product"],
        data["pilot"]["report"]["product"]
    );
    let window = READ_WINDOW.get();
    let spans = SPANS.get();
    for (build, baseline) in [(window, data), (spans, window)] {
        assert_eq!(build["baseline_summary_sha256"], baseline["summary_sha256"]);
        assert_eq!(build["product"], build["report"]["product"]);
    }
    for run in [data, window, &spans["inline_control"], spans] {
        check_campaign(run);
        check_soak(&run["report"]["soak"]);
        for field in ["arch", "kernel", "caddy_sha256"] {
            assert_eq!(run["report"][field], data["report"][field]);
        }
    }
}

#[test]
fn spans_stop_at_invalid_bytes_and_keep_frame_limits_across_segments() {
    let group = &SPANS.get()["added"]["timing"]["/cases"]["timing-spans"];
    assert_eq!(group["private_fields_absent"], true);
    assert_eq!(group["zero_counters"], true);
    let cases = &group["cases"];
    for name in ["ordinary-fields", "metadata-exact", "split-version"] {
        assert_eq!(
            cases[name],
            json!({"outcome":"framed","transactions":[["GET", [], 204]]})
        );
    }
    for name in [
        "target-fragment",
        "name-space",
        "value-control",
        "bad-version",
    ] {
        assert_eq!(
            cases[name],
            json!({"outcome":"malformed_frame","transactions":[]})
        );
    }
    assert_eq!(
        cases["bad-response-version"],
        json!({"outcome":"malformed_frame","transactions":[["GET", [], null]]})
    );
    for name in ["metadata-over", "metadata-del"] {
        assert_eq!(
            cases[name],
            json!({"outcome":"limit_reached","transactions":[]})
        );
    }
}

fn check_soak(soak: &Value) {
    let windows = soak["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 24);
    for sample in windows {
        check_interval(sample, MEASURED, true);
    }
    assert_eq!(soak["mode"], "rolling");
    assert_eq!(
        soak["coverage"],
        json!({"exit":0,"outcomes":{"framed":8},"retained_samples":64,
        "lifetime_completions":MEASURED*windows.len() as u64+WARMUP})
    );
}

#[test]
fn packet_read_window_preserves_boundaries_and_segment_budget() {
    let group = &READ_WINDOW.get()["added"]["timing"]["/cases"]["timing-read-window"];
    assert_eq!(group["private_fields_absent"], true);
    assert_eq!(group["zero_counters"], true);
    let cases = &group["cases"];
    for name in ["split-crlf", "exact-budget"] {
        assert_eq!(cases[name]["transactions"], json!([["GET", [], 204]]));
    }
    for name in ["short-skip", "long-skip"] {
        assert_eq!(
            cases[name]["transactions"],
            json!([["POST", [], 201], ["GET", [], 204]])
        );
    }
    for (name, outcome) in [
        ("bad-first", "malformed_frame"),
        ("bad-last", "malformed_frame"),
        ("over-budget", "segment_budget_exhausted"),
    ] {
        assert_eq!(cases[name], json!({"outcome":outcome,"transactions":[]}));
    }
}

#[test]
fn parser_profiles_compare_the_same_work_and_nested_intervals() {
    let diagnostic = &READ_WINDOW.get()["diagnostic"];
    assert_eq!(diagnostic["requests_per_run"], MEASURED + WARMUP);
    assert_eq!(diagnostic["retirements_per_run"], MEASURED + WARMUP - 64);
    let calls = diagnostic["byte"][0]["callbacks"].as_u64().unwrap();
    assert!(calls > MEASURED + WARMUP);
    for variant in [
        "byte",
        "direct_then_helper",
        "overlapping_tail",
        "bounded_tail",
    ] {
        let runs = diagnostic[variant].as_array().unwrap();
        assert_eq!(runs.len(), 2);
        for run in runs {
            let [total, release, accounting] =
                ["loop_ns", "release_ns", "account_pair_ns"].map(|key| run[key].as_u64().unwrap());
            assert!(total >= release && release >= accounting && accounting > 0);
            assert_eq!(run["callbacks"], calls);
        }
    }
    // The newer probe changes the number of callbacks, not the input.
    let paired = &SPANS.get()["diagnostic"];
    assert_eq!(paired["requests_per_run"], MEASURED + WARMUP);
    let runs = paired["runs"].as_array().unwrap();
    let order = ["read_window", "spans", "spans", "read_window"];
    assert_eq!(runs.len(), order.len());
    for (run, variant) in runs.iter().zip(order) {
        assert_eq!(run["variant"], variant);
        let steps = run["callbacks"].as_u64().unwrap();
        if variant == "read_window" {
            assert_eq!(steps, calls);
        } else {
            assert!((MEASURED + WARMUP..calls).contains(&steps));
        }
        assert!(run["loop_ns"].as_u64().unwrap() > run["release_ns"].as_u64().unwrap());
    }
}
