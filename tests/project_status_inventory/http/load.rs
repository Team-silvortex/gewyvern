//! Check the measurement accounting and actual coverage, not a machine-specific speed target.
use super::{
    CONTENT_LENGTH, FIELD_LINES, Proof, READ_WINDOW, SPANS, STAGE_COST, STATUS_LINE, report_hash,
};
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

fn checked_report(data: &Value) -> &Value {
    let report = &data["report"];
    assert_eq!(report_hash(report.clone()), data["summary_sha256"]);
    assert_eq!(report["profile"], "release");
    assert_eq!(report["sockets"], 8);
    assert_eq!(report["warmup_per_socket"], 512);
    assert_eq!(report["measured_per_socket"], 32768);
    report
}

fn check_campaign(data: &Value) {
    let report = checked_report(data);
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

fn check_status_coverage(run: &Value, statuses: &[Value], windows: u64, released: bool) {
    let total = WARMUP + MEASURED * windows;
    let coverage = &run["coverage"];
    assert_eq!(coverage["exit"], 0);
    assert_eq!(coverage["outcomes"], json!({"framed":8}));
    assert_eq!(coverage["retained_samples"], 64);
    assert_eq!(coverage["lifetime_completions"], total);
    if released && run["mode"] == "baseline" {
        assert!(coverage.get("by_status").is_none());
        assert!(coverage.get("class_samples").is_none());
        return;
    }
    let codes = coverage["by_status"].as_object().unwrap();
    assert_eq!(codes.len(), statuses.len());
    for code in statuses {
        assert_eq!(codes[&code.to_string()]["completed_requests"], total / 8);
    }
    assert_eq!(coverage["class_samples"], total / 4);
}

#[test]
fn mixed_status_load_pairs_distinct_builds_and_counts_each_warmup_once() {
    let proof = Proof::new("classes_load");
    let first = checked_report(&proof.get()["baseline_first"]);
    let second = checked_report(&proof.get()["workspace_first"]);
    for field in ["arch", "kernel", "caddy_sha256", "baseline", "product"] {
        assert_eq!(first[field], second[field], "{field}");
    }
    assert_eq!(second["soak_order"], json!(["rolling", "baseline"]));
    for report in [first, second] {
        check_mixed_report(report, true);
    }
}

#[test]
fn batched_field_lines_compare_the_same_rolling_status_work() {
    let prior = Proof::new("classes_load");
    let before = &prior.get()["workspace_first"]["report"];
    let proof = FIELD_LINES.get();
    let report = checked_report(proof);
    assert_eq!(report["baseline"], before["product"]);
    assert_eq!(report["product"], proof["product"]);
    let alternative = checked_report(&proof["rejected_prefix_helper"]);
    assert_eq!(alternative["baseline"], report["baseline"]);
    assert_ne!(alternative["product"], report["product"]);
    assert_eq!(report["soak_order"], json!(["baseline", "rolling"]));
    assert_eq!(alternative["soak_order"], json!(["rolling", "baseline"]));
    for campaign in [report, alternative] {
        assert_eq!(campaign["caddy_sha256"], before["caddy_sha256"]);
        check_mixed_report(campaign, false);
    }
    let cases = &proof["added"]["timing"]["/cases/timing-spans/cases"];
    assert_eq!(
        cases["empty-ordinary"]["transactions"],
        json!([["GET", [], 204]])
    );
    assert_eq!(
        cases["split-framing"],
        json!({
            "outcome":"framed","transactions":[["POST", [], 200], ["GET", [], 204]]
        })
    );
    for name in [
        "bad-name-cr",
        "bad-coding-cr",
        "missing-lf",
        "duplicate-length",
    ] {
        assert_eq!(
            cases[name],
            json!({"outcome":"malformed_frame","transactions":[]})
        );
    }
    assert_eq!(
        cases["mixed-framing"],
        json!({"outcome":"unsupported_framing","transactions":[]})
    );
}

#[test]
fn status_line_batching_respects_splits_and_preserves_rejection_outcomes() {
    let cases = &STATUS_LINE.get()["added"]["timing"]["/cases/timing-spans/cases"];
    assert_eq!(cases.as_object().unwrap().len(), 13);
    for name in ["split-code", "split-reason", "empty-reason"] {
        assert_eq!(
            cases[name],
            json!({"outcome":"framed","transactions":[["GET",[],204]]})
        );
    }
    for name in ["code-at-edge", "code-over-edge"] {
        assert_eq!(
            cases[name],
            json!({"outcome":"framed","transactions":[["GET",[103],204]]})
        );
    }
    for name in [
        "code-before-tab",
        "code-after-tab",
        "code-low",
        "code-high",
        "bad-tens",
        "bad-units",
        "bad-reason",
        "upgrade",
    ] {
        let outcome = if name == "upgrade" {
            "unsupported_framing"
        } else {
            "malformed_frame"
        };
        assert_eq!(
            cases[name],
            json!({"outcome":outcome,"transactions":[["GET",[],null]]}),
            "{name}"
        );
    }
}

#[test]
fn content_length_batching_keeps_boundaries_and_the_first_error() {
    let group = &CONTENT_LENGTH.get()["added"]["timing"]["/cases"]["timing-length"];
    assert_eq!(group["zero_counters"], true);
    assert_eq!(group["private_fields_absent"], true);
    let cases = group["cases"].as_object().unwrap();
    assert_eq!(cases.len(), 23);
    for (name, result) in cases {
        let (outcome, transactions) = match name.as_str() {
            "length-max" | "length-zero-padded" => {
                ("framed", json!([["HEAD", [], 200], ["GET", [], 204]]))
            }
            "length-split-digit" | "length-split-lf" | "length-no-space" | "length-ows" => {
                ("framed", json!([["POST", [], 200], ["GET", [], 204]]))
            }
            "length-segment-exact" | "length-frame-exact" => ("framed", json!([["GET", [], 204]])),
            "length-segment-over" => ("segment_budget_exhausted", json!([])),
            "length-frame-over" => ("limit_reached", json!([])),
            "length-over" | "length-long" | "length-over-before-junk" => {
                ("limit_reached", json!([["HEAD", [], null]]))
            }
            "length-after-coding" | "length-and-coding" => {
                ("unsupported_framing", json!([["HEAD", [], null]]))
            }
            "length-empty" | "length-negative" | "length-plus" | "length-inner-space"
            | "length-comma" | "length-control" | "length-missing-lf" | "length-duplicate" => {
                ("malformed_frame", json!([["HEAD", [], null]]))
            }
            other => panic!("unexpected length case: {other}"),
        };
        assert_eq!(result["outcome"], outcome, "{name}");
        assert_eq!(result["transactions"], transactions, "{name}");
    }
}

#[test]
fn rolling_stage_cost_pairs_equal_work_and_counts_nested_time_only_once() {
    let proof = STAGE_COST.get();
    let report = checked_report(proof);
    assert_eq!(report["product"], proof["product"]);
    let lines = STATUS_LINE.get();
    let lengths = CONTENT_LENGTH.get();
    let line_profile = checked_transition(report, lines);
    let length_profile = checked_transition(line_profile, lengths);
    let alternate = checked_report(&lengths["shared_span"]);
    check_mixed_report(alternate, false);
    for field in [
        "baseline",
        "statuses",
        "kernel",
        "caddy_sha256",
        "soak_order",
    ] {
        assert_eq!(alternate[field], lengths["report"][field], "{field}");
    }
    assert_ne!(alternate["product"], lengths["product"]);
    let [request, (calls, reads)] = check_stage_work(report);
    let [line_request, (line_calls, line_reads)] = check_stage_work(line_profile);
    let [length_request, (length_calls, length_reads)] = check_stage_work(length_profile);
    assert_eq!(request, line_request);
    assert_eq!(request, length_request);
    assert_eq!(reads, line_reads);
    assert_eq!(reads, length_reads);
    // These counts describe the eight Caddy replies in the recorded workload,
    // not a speed threshold or a fixed saving for arbitrary header layouts.
    assert_eq!(calls, line_calls + 6 * (MEASURED + WARMUP));
    assert_eq!(line_calls, length_calls + 30 * ((MEASURED + WARMUP) / 8));
}

fn checked_transition<'a>(report: &Value, next: &'a Value) -> &'a Value {
    let profile = checked_report(&next["profiled"]);
    let paired = checked_report(next);
    check_mixed_report(paired, false);
    assert_eq!(paired["baseline"], report["product"]);
    assert_eq!(paired["product"], next["product"]);
    assert_eq!(paired["soak_order"], json!(["baseline", "rolling"]));
    for key in ["arch", "kernel", "caddy_sha256", "statuses"] {
        assert_eq!(report[key], profile[key]);
    }
    for key in [
        "arch",
        "kernel",
        "caddy_sha256",
        "statuses",
        "product",
        "harness_sha256",
    ] {
        assert_eq!(profile[key], paired[key]);
    }
    profile
}

fn check_stage_work(report: &Value) -> [(u64, u64); 2] {
    assert_eq!(
        report["statuses"],
        json!([200, 302, 404, 503, 201, 307, 413, 504])
    );
    let codes = report["statuses"].as_array().unwrap();
    let rounds = report["rounds"].as_array().unwrap();
    assert_eq!(rounds.len(), 6);
    let mut orders = BTreeSet::new();
    let mut work = BTreeSet::new();
    let retired = MEASURED + WARMUP - 64;
    for round in rounds {
        let runs = round.as_array().unwrap();
        let order: Vec<_> = runs.iter().map(|r| r["mode"].as_str().unwrap()).collect();
        let mut modes = order.clone();
        modes.sort_unstable();
        assert_eq!(modes, ["counts", "rolling", "timed"]);
        assert!(orders.insert(order));
        for run in runs {
            check_interval(run, MEASURED, true);
            check_status_coverage(run, codes, 1, false);
            if run["mode"] == "rolling" {
                assert!(run.get("stages").is_none());
                continue;
            }
            let timed = run["mode"] == "timed";
            let stages = &run["stages"];
            let mut parser = 0;
            let mut release = 0;
            let mut releases = 0;
            work.insert(["request", "response"].map(|side| {
                let get = |key: &str| stages[side][key].as_u64().unwrap();
                let reads = get("read_ns");
                let outer = get("release_ns");
                let rest = get("loop_ns")
                    .checked_sub(reads)
                    .unwrap()
                    .checked_sub(outer)
                    .unwrap();
                assert_eq!(rest > 0, timed);
                assert_eq!(reads > 0, timed);
                assert_eq!(outer > 0, timed && get("releases") > 0);
                assert!(get("callbacks") >= get("refills") && get("refills") >= MEASURED + WARMUP);
                parser += rest;
                release += outer;
                releases += get("releases");
                (get("callbacks"), get("refills"))
            }));
            assert_eq!(releases, retired);
            assert_eq!(stages["request"]["accounts"], retired);
            assert_eq!(stages["response"]["accounts"], 0);
            assert_eq!(stages["response"]["account_ns"], 0);
            // Accounting lives on the request side even if the other direction retires a pair.
            let accounts = stages["request"]["account_ns"].as_u64().unwrap();
            assert_eq!(accounts > 0, timed);
            assert_eq!(release > accounts, timed);
            assert_eq!(stages["release_excluding_accounts_ns"], release - accounts);
            assert_eq!(stages["parser_remainder_ns"], parser);
        }
    }
    assert_eq!(
        work.len(),
        1,
        "different callback or refill counts between probes"
    );
    work.pop_first().unwrap()
}

fn check_mixed_report(report: &Value, released: bool) {
    assert_eq!(report["baseline"]["version"], "gewyvern 2.8.4");
    assert_ne!(
        report["baseline"]["cli_sha256"],
        report["product"]["cli_sha256"]
    );
    assert_eq!(
        report["statuses"],
        json!([200, 302, 404, 503, 201, 307, 413, 504])
    );
    let codes = report["statuses"].as_array().unwrap();
    let rounds = report["rounds"].as_array().unwrap();
    assert_eq!(rounds.len(), 6);
    let check_sample = |sample: &Value, attached| {
        check_interval(sample, MEASURED, attached);
        if report.get("soak_order").is_some() {
            for key in ["host_cpu_some_us", "client_cpu_some_us"] {
                assert!(sample.get(key).is_some_and(|v| v.is_null() || v.is_u64()));
            }
        }
    };
    let mut orders = BTreeSet::new();
    for round in rounds {
        let runs = round.as_array().unwrap();
        let order: Vec<_> = runs.iter().map(|r| r["mode"].as_str().unwrap()).collect();
        let mut modes = order.clone();
        modes.sort_unstable();
        assert_eq!(modes, ["baseline", "off", "rolling"]);
        assert!(orders.insert(order));
        for run in runs {
            let attached = run["mode"] != "off";
            check_sample(run, attached);
            if attached {
                check_status_coverage(run, codes, 1, released);
            } else {
                assert!(run.get("coverage").is_none());
            }
        }
    }
    for (field, mode) in [("baseline_soak", "baseline"), ("soak", "rolling")] {
        let soak = &report[field];
        assert_eq!(soak["mode"], mode);
        let windows = soak["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 24);
        for sample in windows {
            check_sample(sample, true);
        }
        check_status_coverage(soak, codes, windows.len() as u64, released);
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
