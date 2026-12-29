//! The comparison baseline is the synchronous working tree, not a release.
use super::*;

fn comparison() -> Value {
    let evidence: Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_capture_pipeline_linux_arm64_20261229.json",
    ))
    .unwrap();
    let status: Value = serde_json::from_str(&read_repo_file(
        "project/status/evidence/gewyvern_publication_20261229.json",
    ))
    .unwrap();
    assert_eq!(evidence["schema_version"], 1);
    assert_eq!(evidence["working_tree"], true);
    assert_eq!(evidence["release_artifact"], false);
    assert_eq!(evidence["status_maturity_promoted"], false);
    assert_eq!(evidence["execution"]["physical_host_count"], 1);
    assert_eq!(evidence["execution"]["real_kernel_bpf"], true);
    assert_eq!(evidence["execution"]["host_traffic_used"], false);
    assert_eq!(evidence["execution"]["concurrent_load_runs"], false);
    assert_eq!(evidence["source_base_revision"], status["source"]["base"]);
    let binaries = &evidence["builds"]["binaries"];
    assert_eq!(binaries["parts"], status["source"]["collector_sha256"]);
    assert_ne!(binaries["sync"], binaries["parts"]);
    assert_eq!(binaries["verify"], status["source"]["gate_runner_sha256"]);
    assert_eq!(binaries["press"], status["source"]["control_runner_sha256"]);
    for digest in binaries.as_object().unwrap().values() {
        let digest = digest.as_str().unwrap();
        assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    evidence
}

#[test]
fn same_limits_cover_both_orders_recovery_and_an_hour_per_build() {
    let data = comparison();
    let production = &data["production"];
    assert_eq!(production["validation_capture_used"], false);
    assert_eq!(production["real_production_binary"], true);
    assert_eq!(production["window_ms"], 200);
    assert_eq!(production["max_facts"], 4096);
    assert_eq!(production["ring_kib"], 256);
    assert_eq!(production["tight_ring_kib"], 128);
    let runs = rows(&production["runs"]);
    assert_eq!(runs.len(), 20);
    check_measured_runs(runs);
    assert_eq!(data["execution"]["vcpu"], 4);
    let hours = rows(&production["hours"]);
    check_hours(hours, &["sync", "parts"]);
    assert_eq!(hours[0]["label"], hours[1]["label"]);
    let excluded = rows(&data["excluded_attempts"]);
    for prior in ["hours", "retry", "matched", "matched2", "idle", "matched3"] {
        assert!(excluded.iter().any(|trial| trial["trial"] == prior));
    }
    for trial in excluded {
        for group in [production, &data["reduced_vcpu"]] {
            for series in ["runs", "hours"] {
                assert!(
                    rows(&group[series])
                        .iter()
                        .all(|r| r["label"] != trial["trial"])
                );
            }
        }
        if let Some(d) = trial.get("diagnostic") {
            assert!(n(&d["elapsed_ms"]) >= 240_000);
            assert!(n(&d["workers_done"]) < n(&d["workers_total"]));
        }
        assert_eq!(trial["limit_seconds"], 240);
        assert_eq!(trial["status"], "worker_group_deadline");
        assert_eq!(trial["final_accounting_available"], false);
        assert_eq!(trial["test_exit"], 101);
        assert_eq!(trial.get("production_exit"), Some(&Value::Null));
        assert_eq!(
            n(&trial["unfinished_group"]),
            n(&trial["completed_groups"]) + 1
        );
    }
    for kind in [
        "live",
        "live_api",
        "steps_api",
        "steps_tight_api",
        "forced_ring",
        "repeat_api",
    ] {
        let selected: Vec<_> = runs.iter().filter(|r| r["kind"] == kind).collect();
        let single = matches!(kind, "forced_ring" | "repeat_api");
        assert_eq!(selected.len(), if single { 2 } else { 4 });
        let order: Vec<_> = selected
            .iter()
            .map(|r| r["build"].as_str().unwrap())
            .collect();
        assert!(matches!(&order[..2], ["sync", "parts"] | ["parts", "sync"]));
        if !single {
            assert_eq!(order[0], order[3]);
            assert_eq!(order[1], order[2]);
        }
        for run in selected {
            assert_eq!(
                run["ring_kib"],
                if kind == "steps_tight_api" { 128 } else { 256 }
            );
        }
    }
    check_intervals(production);
    assert_eq!(rows(&production["intervals"]).len(), 6);
}

fn check_measured_runs(runs: &[Value]) {
    check_runs(runs);
    for run in runs {
        for cycle in rows(&run["cycles"]) {
            if run["kind"] == "forced_ring" {
                assert!(cycle.get("load").is_none());
                continue;
            }
            let load = rows(&cycle["load"]);
            assert_eq!(load.len(), 10);
            assert!(load.iter().all(|sample| n(sample) > 0));
            assert!(load[3..7].windows(2).all(|v| n(&v[0]) <= n(&v[1])));
            assert!(n(&load[7]) <= n(&load[8]) && n(&load[9]) <= n(&load[8]));
        }
    }
}

#[test]
fn keep_cpu_profiles_and_intermediate_builds_separate() {
    let data = comparison();
    let production = &data["production"];
    let earlier = &data["intermediate"];
    assert_eq!(rows(&earlier["runs"]).len(), 6);
    check_measured_runs(rows(&earlier["runs"]));
    check_intervals(earlier);
    let reduced = &data["reduced_vcpu"];
    assert_eq!(reduced["vcpu"], 2);
    assert_eq!(reduced["ring_kib"], production["ring_kib"]);
    let runs = rows(&reduced["runs"]);
    let pairs = [
        ("live_api", ["sync", "parts"]),
        ("live_api", ["parts", "sync"]),
        ("repeat_api", ["parts", "sync"]),
        ("steps_api", ["sync", "parts"]),
        ("steps_api", ["parts", "sync"]),
    ];
    assert_eq!(runs.len(), 2 * pairs.len());
    let mut guests = std::collections::BTreeSet::new();
    for (pair, (kind, builds)) in runs.as_chunks::<2>().0.iter().zip(pairs) {
        assert_eq!(pair[0]["label"], pair[1]["label"]);
        assert!(guests.insert(pair[0]["label"].as_str().unwrap()));
        for (run, build) in pair.iter().zip(builds) {
            assert_eq!(run["kind"], kind);
            assert_eq!(run["build"], build);
        }
    }
    check_measured_runs(runs);
    check_intervals(reduced);
    let hours = rows(&reduced["hours"]);
    check_hours(hours, &["sync", "parts"]);
    assert_eq!(hours[0]["label"], hours[1]["label"]);
    assert_ne!(hours[0]["label"], production["hours"][0]["label"]);
}

#[test]
fn timing_witnesses_only_describe_interior_windows_from_separate_probes() {
    let data = comparison();
    let timing = &data["timing"];
    assert_eq!(timing["instrumented"], true);
    assert_eq!(timing["production_counters_pooled"], false);
    let groups = rows(&timing["groups"]);
    assert_eq!(groups.len(), 5);
    for (i, group) in groups.iter().enumerate() {
        let order = rows(&group["order"]);
        assert_eq!(order.len(), 2);
        let builds = rows(&order[0]);
        assert!(builds.iter().eq(rows(&order[1]).iter().rev()));
        let stages: &[u64] = if i == 4 {
            &[12_000, 16_000, 20_000, 24_000, 12_000]
        } else {
            &[0]
        };
        let samples = rows(&group["rows"]);
        assert_eq!(samples.len(), stages.len() * builds.len());
        if i >= 3 {
            assert_eq!(builds.len(), 2);
            assert!(builds.contains(&Value::from("st")) && builds.contains(&Value::from("bt")));
        }
        let mut seen = std::collections::BTreeSet::new();
        for row in samples {
            let build = row["build"].as_str().unwrap();
            assert!(builds.contains(&row["build"]));
            assert_eq!(
                data["builds"]["binaries"][build].as_str().unwrap().len(),
                64
            );
            let stage = n(&row["stage"]) as usize;
            assert!(seen.insert((build, stage)), "duplicate probe stage");
            assert_eq!(row["target"], stages[stage - 1]);
            load_counts(
                &row["counts"],
                if stages.len() == 1 {
                    9_600_000
                } else {
                    1_600_000
                },
            );
            let count = n(&row["n"]);
            assert!(count >= 200 && n(&row["full"]) <= count);
            assert_eq!(row.get("thread").is_some(), matches!(i, 1 | 2));
            for (j, q) in [50, 95, 99, 100].into_iter().enumerate() {
                let rank = (count * q).div_ceil(100);
                let below = n(&row["ranks"][j][0]);
                let through = below + n(&row["ranks"][j][1]);
                assert!(below < rank && rank <= through && through <= count);
                let total = n(&row["cut_to_complete_us"][j]);
                assert!(total >= n(&row["handoff_us"][j]));
                assert!(total >= n(&row["prepare_and_publish_us"][j]));
                assert!(n(&row["first_age_ms"][j]) >= n(&row["last_age_ms"][j]));
                assert!(n(&row["cut_interval_us"][j]) >= 200_000);
                if j > 0 {
                    assert!(total >= n(&row["cut_to_complete_us"][j - 1]));
                }
            }
        }
    }
}

#[test]
fn full_windows_and_loss_are_different_and_boundary_counts_are_not_interior_samples() {
    let data = comparison();
    let timing = &data["timing"];
    let pressure = &timing["window_pressure"];
    for key in ["max_facts", "window_ms", "ring_kib"] {
        assert_eq!(pressure[key], data["production"][key]);
    }
    let trials = rows(&pressure["rows"]);
    assert_eq!(trials.len(), 8);
    let mut labels = std::collections::BTreeSet::new();
    for (i, pair) in trials.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!(pair[0]["label"], pair[1]["label"]);
        assert!(labels.insert(pair[0]["label"].as_str().unwrap()));
        let order = if matches!(i, 0 | 3) {
            ["bt", "st"]
        } else {
            ["st", "bt"]
        };
        for (run, build) in pair.iter().zip(order) {
            assert_eq!(run["vcpu"], if i < 2 { 4 } else { 2 });
            assert_eq!(run["build"], build);
            let [_, _, ring, limit] = load_counts(&run["counts"], 800_000);
            assert_eq!(run["exit"], 3);
            assert!(n(&run["ring"]) <= ring && n(&run["limit"]) <= limit);
            assert!(n(&run["limit_windows"]) <= n(&run["full"]));
            assert!(n(&run["full"]) <= n(&run["windows"]));
            let w = rows(&run["max_drop_window"]);
            // The kernel may have counted observations not yet drained at either cut.
            assert_eq!(
                n(&w[0]) + n(&w[4]),
                n(&w[1]) + n(&w[2]) + n(&w[3]) + n(&w[5])
            );
            assert_eq!(w[1], pressure["max_facts"]);
            assert!(n(&w[3]) > 0 && n(&w[3]) <= n(&run["limit"]));
            assert!(n(&run["limit"]) <= n(&w[3]) * n(&run["limit_windows"]));
            for (name, value) in [("loss_cut_us", &w[6]), ("loss_previous_publish_us", &w[7])] {
                let q = rows(&run[name]);
                assert!(q.windows(2).all(|v| n(&v[0]) <= n(&v[1])));
                assert!((n(&q[0])..=n(&q[3])).contains(&n(value)));
            }
        }
    }
    assert!(
        trials
            .iter()
            .any(|r| n(&r["limit_windows"]) < n(&r["full"]))
    );
    assert!(trials.iter().any(|r| n(&r["limit"]) < n(&r["counts"][3])));

    // Four-vCPU rows are the same two runs as the timing table, not two new pairs.
    let ramps = &timing["groups"][4];
    for stage in rows(&ramps["rows"]).iter().filter(|r| r["stage"] == 4) {
        assert_eq!(stage["target"], pressure["target"]);
        let mut totals = [0u64; 4];
        let mut elapsed = 0;
        let mut windows = 0;
        for r in trials[..4].iter().filter(|r| r["build"] == stage["build"]) {
            elapsed += n(&r["elapsed_ms"]);
            windows += n(&r["windows"]);
            for (sum, v) in totals.iter_mut().zip(rows(&r["counts"])) {
                *sum += n(v);
            }
        }
        assert_eq!(stage["elapsed_ms"], elapsed);
        assert_eq!(stage["n"], windows);
        assert_eq!(stage["counts"], serde_json::json!(totals));
    }
}
