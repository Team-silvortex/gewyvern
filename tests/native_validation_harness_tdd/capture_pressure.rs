//! Reconcile the archived measurements without imposing machine-specific speed thresholds.
use super::read_repo_file;
use serde_json::Value;

#[path = "capture_pressure_pipeline.rs"]
mod pipeline;

fn proof() -> Value {
    let data: Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_capture_pressure_linux_arm64_20261228.json",
    ))
    .unwrap();
    assert_eq!(data["schema_version"], 1);
    assert_eq!(data["release_artifact"], false);
    assert_eq!(data["status_maturity_promoted"], false);
    assert_eq!(data["execution"]["real_kernel_bpf"], true);
    assert_eq!(data["execution"]["host_traffic_used"], false);
    assert_eq!(data["production"]["real_production_binary"], true);
    assert_eq!(data["production"]["validation_capture_used"], false);
    assert_eq!(data["synthetic"]["live_kernel_events"], false);
    data
}

fn n(value: &Value) -> u64 {
    value.as_u64().unwrap()
}

fn rows(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn load_counts(counts: &Value, offered: u64) -> [u64; 4] {
    let [matched, retained, ring, limit] = std::array::from_fn(|i| n(&counts[i]));
    assert_eq!(matched, offered);
    assert_eq!(matched, retained + ring + limit);
    assert!(retained > 0);
    [matched, retained, ring, limit]
}

fn terminal(run: &Value, totals: [u64; 4], incomplete: &Value) {
    for (i, count) in totals.iter().enumerate() {
        assert_eq!(n(&run["terminal"][i]), *count);
    }
    let lost = totals[2] + totals[3] > 0;
    assert_eq!(incomplete, lost);
    assert_eq!(run["exit"], if lost { 3 } else { 0 });
    assert_eq!(run["final_accounted"], true);
    assert_eq!(run["detached"], true);
}

#[test]
fn cli_load_and_paced_recovery_reconcile_with_the_same_terminal() {
    let data = proof();
    let runs = rows(&data["production"]["runs"]);
    for build in ["baseline", "candidate"] {
        for (kind, expected) in [
            ("live", 2),
            ("live_api", 2),
            ("forced_ring", 1),
            ("steps", 2),
            ("steps_api", 2),
            ("repeat", 1),
            ("repeat_api", 1),
        ] {
            assert_eq!(
                runs.iter()
                    .filter(|r| r["build"] == build && r["kind"] == kind)
                    .count(),
                expected
            );
        }
    }
    assert_eq!(runs.len(), 26);
    for (run, kind) in runs[22..]
        .iter()
        .zip(["forced_ring", "live", "steps", "steps_api"])
    {
        assert_eq!(run["build"], "json_fix");
        assert_eq!(run["kind"], kind);
    }
    check_runs(runs);
}

fn check_runs(runs: &[Value]) {
    for (pos, run) in runs.iter().enumerate() {
        assert_eq!(run["order"], pos + 1);
        let kind = run["kind"].as_str().unwrap();
        let (cycles, offered, control) = match kind {
            "forced_ring" => (1, 16_384, 80_000),
            "steps" | "steps_api" | "steps_tight_api" => (5, 800_000, 8_000),
            "repeat" | "repeat_api" => (12, 4_800_000, 8_000),
            "live" | "live_api" => (1, 4_800_000, 8_000),
            _ => panic!("unexpected pressure mode {kind}"),
        };
        assert_eq!(rows(&run["cycles"]).len(), cycles);
        assert_eq!(n(&run["control_each"]), control);
        let mut totals = [0u64; 4];
        for (i, c) in rows(&run["cycles"]).iter().enumerate() {
            let counters = load_counts(&c["counts"], offered);
            if kind == "forced_ring" {
                assert!(counters[2] > 0);
                assert_eq!(counters[3], 0);
            } else if kind.starts_with("steps") {
                assert_eq!(n(&c["target"]), [12_000, 16_000, 20_000, 24_000, 12_000][i]);
            } else {
                assert!(counters[3] > 0);
            }
            if kind.ends_with("_api") {
                let health = rows(&c["health_matched"]);
                assert_eq!(health.len() as u64, offered / 200_000);
                let warm = totals[0] + control;
                let mut last = warm;
                for (j, value) in health.iter().enumerate() {
                    assert!(n(value) > last && n(value) <= warm + (j as u64 + 1) * 200_000);
                    last = n(value);
                }
            } else {
                assert!(c.get("health_matched").is_none());
            }
            if kind.starts_with("repeat") {
                let idle = &c["idle"];
                assert!(n(&idle[2]) >= n(&idle[0]) && n(&idle[0]) > 0);
                assert!(n(&idle[3]) > 0 && n(&idle[4]) > 0);
            }
            for (total, delta) in totals.iter_mut().zip(counters) {
                *total += delta;
            }
            // Both controls must be lossless, even if the pressure phase was not.
            totals[0] += control * 2;
            totals[1] += control * 2;
        }
        terminal(run, totals, &run["terminal"][4]);
    }
}

#[test]
fn earlier_window_experiment_keeps_both_intermediate_runs_separate() {
    let data = proof();
    let runs = rows(&data["production"]["before_window_adjustment"]);
    assert_eq!(runs.len(), 2);
    for run in runs {
        assert_eq!(run["build"], "before_window_adjustment");
        let cycles = rows(&run["cycles"]);
        assert_eq!(cycles.len(), 5);
        let mut totals = [0; 4];
        for (cycle, target) in cycles.iter().zip([12_000, 16_000, 20_000, 24_000, 12_000]) {
            assert_eq!(n(&cycle[0]), target);
            assert!(n(&cycle[1]) > 0 && n(&cycle[6]) > 0);
            let counts = &rows(cycle)[2..6];
            assert_eq!(n(&counts[0]), counts[1..].iter().map(n).sum::<u64>());
            for (total, delta) in totals.iter_mut().zip(counts) {
                *total += n(delta);
            }
            totals[0] += 16_000;
            totals[1] += 16_000;
        }
        for (i, value) in totals.into_iter().enumerate() {
            assert_eq!(n(&run["terminal"][i]), value);
        }
    }
}

fn publication(buckets: &Value, percentiles: &Value, samples: u64) {
    assert!(samples > 0);
    let mut seen = 0;
    let mut previous = 0;
    for bucket in rows(buckets) {
        let (us, frequency) = (n(&bucket[0]), n(&bucket[1]));
        assert!(us > previous && frequency > 0);
        for (i, q) in [50, 95, 99, 100].into_iter().enumerate() {
            let rank = (samples * q).div_ceil(100);
            if seen < rank && rank <= seen + frequency {
                assert_eq!(n(&percentiles[i]), us);
            }
        }
        seen += frequency;
        previous = us;
    }
    assert_eq!(seen, samples);
}

#[test]
fn cli_publication_percentiles_pool_observations_not_per_run_percentiles() {
    let data = proof();
    let production = &data["production"];
    assert_eq!(rows(&production["intervals"]).len(), 9);
    check_intervals(production);
}

fn check_intervals(production: &Value) {
    fn key(row: &Value) -> (&str, &str) {
        (
            row["build"].as_str().unwrap(),
            row["kind"].as_str().unwrap(),
        )
    }
    let mut totals = std::collections::BTreeMap::<_, u64>::new();
    for run in rows(&production["runs"]) {
        let kind = run["kind"].as_str().unwrap();
        // Paced steps retain separate distributions; a forced stop has none.
        if kind.starts_with("live") || kind.starts_with("repeat") {
            *totals.entry(key(run)).or_default() += rows(&run["cycles"])
                .iter()
                .map(|c| n(&c["load"][2]))
                .sum::<u64>();
        }
    }
    for row in rows(&production["intervals"]) {
        let total = totals
            .remove(&key(row))
            .expect("unmatched or repeated interval group");
        assert_eq!(n(&row["n"]), total);
        publication(&row["histogram"], &row["us"], total);
    }
    assert!(totals.is_empty(), "missing interval groups: {totals:?}");
}

#[test]
fn cli_hour_accounts_for_running_backlog_and_final_drain() {
    let data = proof();
    let hours = rows(&data["production"]["hours"]);
    check_hours(hours, &["baseline", "candidate", "json_fix"]);
}

fn check_hours(hours: &[Value], builds: &[&str]) {
    assert_eq!(hours.len(), builds.len());
    for (hour, &build) in hours.iter().zip(builds) {
        assert_eq!(hour["build"], build);
        assert_eq!(hour["control_each"], 8_000);
        assert_eq!(hour["idle_seconds"], 30);
        let groups = rows(&hour["chunks"]);
        let count = groups.len() as u64;
        assert_eq!(n(&hour["health_progress_samples"]), 24 * count);
        let (mut elapsed, mut ticks, mut intervals) = (0, 0, 0);
        let mut prior = [8_000, 8_000, 0, 0];
        for (i, group) in groups.iter().enumerate() {
            assert!(elapsed < 3_600_000);
            elapsed += n(&group[0]);
            ticks += n(&group[1]);
            intervals += n(&group[2]);
            assert!(n(&group[3]) <= n(&group[4]));
            assert!(n(&group[5]) <= n(&group[7]));
            assert!(n(&group[14]) <= n(&group[15]) && n(&group[15]) <= n(&group[16]));
            // In-flight records can still be in the ring at this checkpoint.
            for (k, last) in prior.iter_mut().enumerate() {
                let now = n(&group[10 + k]);
                assert!(now >= *last);
                *last = now;
            }
            assert!(prior[0] <= 8_000 + (i as u64 + 1) * 4_800_000);
            assert!(prior[0] >= prior[1] + prior[2] + prior[3]);
        }
        assert!(elapsed >= 3_600_000);
        assert_eq!(n(&hour["elapsed_ms"]), elapsed);
        assert_eq!(n(&hour["cpu_ticks"]), ticks);
        assert_eq!(n(&hour["n_intervals"]), intervals);
        publication(&hour["interval_histogram"], &hour["interval_us"], intervals);
        assert_eq!(
            groups.iter().map(|c| n(&c[16])).max(),
            Some(n(&hour["interval_us"][3]))
        );
        let samples = n(&hour["rss_samples"]);
        assert_eq!(samples, intervals + 2 * count);
        let mut previous = 0;
        for (i, q) in [50, 95, 99, 100].into_iter().enumerate() {
            let rank = (samples * q).div_ceil(100);
            let witness = &hour["rss_ranks"][i];
            let below = n(&witness[0]);
            let through = below + n(&witness[1]);
            assert!(below < rank && rank <= through && through <= samples);
            let at = n(&hour["rss_kib"][i]);
            assert!(at >= previous && at > 0);
            previous = at;
        }
        assert_eq!(groups.iter().map(|c| n(&c[4])).max(), Some(previous));
        let mut totals = load_counts(&hour["load_counts"], count * 4_800_000);
        assert!(totals[3] > 0);
        for (i, last) in prior.iter().enumerate() {
            let control = if i < 2 { 8_000 } else { 0 };
            assert!(*last <= totals[i] + control);
            totals[i] += 2 * control;
        }
        terminal(hour, totals, &hour["incomplete"]);
    }
}

fn histogram(values: &Value, samples: u64) {
    let overflow = n(&values[4]);
    assert!(overflow <= samples);
    let mut previous = 0;
    for (i, q) in [50, 95, 99].into_iter().enumerate() {
        let rank = (samples * q).div_ceil(100);
        assert_eq!(values[i].is_null(), rank > samples - overflow);
        if rank <= samples - overflow {
            let us = n(&values[i]);
            assert!(us >= previous);
            previous = us;
        }
    }
}

fn phase(p: &Value, candidate: bool, paused: bool, analysis: bool) {
    let delivered = n(&p["delivered"]);
    let dropped = n(&p["drops"]);
    assert_eq!(n(&p["events"]), delivered + dropped);
    assert!(delivered > 0 && n(&p["warmup_events"]) >= n(&p["warmup_drops"]));
    assert!(n(&p["gaps"]) <= n(&p["warmup_drops"]) + dropped);
    histogram(&p["accept_us"], delivered);
    assert_eq!(p.get("completion_us").is_some(), analysis);
    if analysis {
        histogram(&p["completion_us"], delivered);
        // Stage profiling includes a separately flushed warmup batch.
        let warm = n(&p["warmup_events"]) - n(&p["warmup_drops"]);
        assert_eq!(
            n(&p["analysis_call_peaks_us"][0]),
            warm.div_ceil(256) + delivered.div_ceil(256)
        );
    }
    assert_eq!(p.get("batches").is_some(), analysis && candidate);
    if analysis && candidate {
        let batches = n(&p["batches"]);
        assert_eq!(batches, delivered.div_ceil(256));
        assert_eq!(n(&p["oldest_us"][3]), n(&p["completion_us"][3]));
        histogram(&p["oldest_us"], batches);
        histogram(&p["analysis_wall_us"], batches);
    }
    if paused {
        assert!(dropped > 0);
    }
    assert_eq!(p.get("recovery").is_some(), paused && candidate);
    if paused && candidate {
        let split = &p["recovery"];
        let (queued, fresh) = (n(&split["queued"]), n(&split["fresh"]));
        assert!(queued > 0 && fresh > 0);
        assert_eq!(queued + fresh, delivered);
        histogram(&split["queued_us"], queued);
        histogram(&split["fresh_us"], fresh);
    }
}

#[test]
fn tcp_batches_and_pause_timing_only_count_delivered_records() {
    let evidence = proof();
    let runtime = &evidence["runtime"];
    assert_eq!(runtime["limits"]["batch"], 256);
    assert_eq!(runtime["cpu_sensitivity"]["guest_vcpu"], 2);
    for fixture in [runtime, &runtime["cpu_sensitivity"]] {
        for (key, analysis) in [("runs", true), ("stream_only", false)] {
            let runs = rows(&fixture[key]);
            assert_eq!(runs.len(), 4);
            for (i, run) in runs.iter().enumerate() {
                let candidate = i == 1 || i == 2;
                assert_eq!(
                    run["build"],
                    if candidate { "candidate" } else { "baseline" }
                );
                assert_eq!(run["order"], i + 1);
                let normal = rows(&run["normal"]);
                assert_eq!(normal.len(), 2);
                for p in normal {
                    phase(p, candidate, false, analysis);
                }
                phase(&run["paused"], candidate, true, analysis);
            }
        }
    }
}

#[test]
fn tcp_memory_compares_like_for_like_teardown_before_diagnostic_trim() {
    let evidence = proof();
    let runtime = &evidence["runtime"];
    let control = &runtime["allocator_control"];
    assert_eq!(control["analyzed_in_production"], false);
    for (suite, first) in [(runtime, "candidate"), (control, "baseline")] {
        let soaks = rows(&suite["soaks"]);
        assert_eq!(soaks.len(), 2);
        assert_eq!(soaks[0]["build"], first);
        assert_ne!(soaks[0]["build"], soaks[1]["build"]);
        for soak in soaks {
            assert_eq!(soak["forced_trim_during_load"], false);
            assert_eq!(soak["restart_replay"], true);
            assert_eq!(soak["seconds_idle"], 30);
            assert_eq!(soak["phase_seconds"], 1200);
            for i in 2..=5 {
                assert_eq!(n(&soak["before_trim"][i]), n(&soak["after_trim"][i]));
            }
            let cycles = rows(&soak["cycles"]);
            assert_eq!(cycles.len(), 3);
            let (mut events, mut lost, mut warmup_lost) = (0, 0, 0);
            for p in cycles {
                phase(p, soak["build"] == "candidate", false, true);
                assert_eq!(n(&p["gaps"]), n(&p["warmup_drops"]) + n(&p["drops"]));
                events += n(&p["events"]);
                lost += n(&p["drops"]);
                warmup_lost += n(&p["warmup_drops"]);
                assert_eq!(n(&p["measurement_samples"][0]), 1201);
                assert_eq!(n(&p["measurement_samples"][1]), 41);
                let clean = &p["clean"];
                for point in [clean, &p["idle"]] {
                    assert_eq!(n(&point[7]) + n(&point[9]), n(&point[8]) + n(&point[10]));
                    for i in [4, 5] {
                        assert_eq!(n(&point[i]), n(&soak["initial"][i]));
                    }
                }
                for i in [2, 3] {
                    assert_eq!(n(&clean[i]), n(&cycles[0]["clean"][i]));
                }
            }
            assert_eq!(n(&soak["measured_events"]), events);
            assert_eq!(n(&soak["measured_drops"]), lost);
            assert_eq!(n(&soak["warmup_drops"]), warmup_lost);
            assert_eq!(soak["normal_windows_complete"], lost + warmup_lost == 0);
        }
    }
}

#[test]
fn catalog_restart_and_legacy_kernel_preserve_publication_boundaries() {
    let evidence = proof();
    let catalog = &evidence["production"]["catalog_restart"];
    for key in [
        "ok",
        "run_id_changed",
        "same_registry",
        "changed_between_windows",
        "running_and_archive_agree",
        "detached",
    ] {
        assert_eq!(catalog[key], true);
    }
    assert_eq!(catalog["observations_per_run"], 128);
    let unsupported = &evidence["compatibility"];
    assert_eq!(unsupported["code"], "capture_netns_cookie_unsupported");
    assert_eq!(unsupported["production_udp_supported"], false);
    assert_eq!(unsupported["retryable"], false);
    assert_eq!(unsupported["exit"], 1);
    assert_eq!(unsupported["empty_output"], true);
    assert_eq!(unsupported["no_attachment"], true);
    assert_eq!(unsupported["verifier_dump_exposed"], false);
    let regression = &unsupported["json_regression"];
    assert_eq!(regression["before"]["whole_stderr_parses"], false);
    assert_eq!(regression["after"]["whole_stderr_parses"], true);
    assert_eq!(regression["after"]["libbpf_lines"], 0);
    assert_eq!(regression["after"]["stdout_bytes"], 0);
    assert_ne!(
        evidence["builds"]["json_fix"]["gewyvern"],
        evidence["builds"]["candidate"]["gewyvern"]
    );
}
