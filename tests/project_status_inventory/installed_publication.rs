//! The publication gate ends at a saved read. It does not certify live identity.
use gewyvern_capture_contract::{CaptureSnapshot, CaptureState};
use serde_json::Value;
use std::collections::BTreeSet;

fn record() -> Value {
    serde_json::from_str(include_str!(
        "../../project/status/evidence/gewyvern_publication_installed_20261230.json"
    ))
    .unwrap()
}

fn snapshot(value: &Value) -> CaptureSnapshot {
    let s: CaptureSnapshot = serde_json::from_value(value.clone()).unwrap();
    assert!(s.valid_accounting() && s.reconciles());
    assert!(s.cgroup.starts_with("/sys/fs/cgroup/example-"));
    assert_eq!(s.decode_rejected, 0);
    s
}

fn pressure(summary: &Value, control: u64, load: u64) {
    assert_eq!(summary["template_id"], "dns_udp_process");
    assert_eq!(summary["ring_kib"], 256);
    assert_eq!(summary["window_ms"], 200);
    assert_eq!(summary["max_facts"], 4096);
    let cycles = summary["cycles"].as_array().unwrap();
    assert_eq!(cycles.len(), 1);
    let cycle = &cycles[0];
    let warm = snapshot(&cycle["warm"]);
    let drained = snapshot(&cycle["drained"]);
    let mut recovered = snapshot(&cycle["recovered"]);
    for s in [&warm, &drained, &recovered] {
        assert_eq!(s.run_id, warm.run_id);
        assert_eq!(s.udp_port, warm.udp_port);
        assert_eq!(s.cgroup, warm.cgroup);
        assert_eq!(s.state, CaptureState::Running);
        assert!(!s.final_accounted);
    }
    assert_eq!(warm.retained, control);
    assert!(!warm.incomplete && !warm.has_loss());
    assert!(drained.incomplete && recovered.incomplete);
    assert_eq!(drained.kernel.matched, control + load);
    assert!(drained.retained > control);
    assert_eq!(recovered.retained, drained.retained + control);
    assert_eq!(recovered.kernel.matched, 2 * control + load);
    assert_eq!(recovered.kernel.ring_dropped, drained.kernel.ring_dropped);
    assert_eq!(recovered.userspace_dropped, drained.userspace_dropped);
    recovered.state = CaptureState::Stopped;
    recovered.final_accounted = true;
    assert_eq!(recovered, snapshot(&summary["terminal"]));
    assert_eq!(summary["exit_code"], 3);
    if summary["api"] == true {
        assert!(drained.userspace_dropped > 0);
        let running = &cycle["running_load"];
        assert_eq!(running["expected_observations"], load);
        let progress = running["health_matched"].as_array().unwrap();
        assert_eq!(progress.len(), 24);
        let mut previous = control;
        for point in progress {
            let n = point.as_u64().unwrap();
            assert!(n > previous && n <= drained.kernel.matched);
            previous = n;
        }
    } else {
        assert!(cycle["running_load"].is_null());
        assert!(drained.kernel.ring_dropped > 0);
        assert_eq!(drained.userspace_dropped, 0);
    }
}

#[test]
fn installed_products_keep_pressure_recovery_and_detach_separate() {
    let data = record();
    let source = &data["source"];
    assert_eq!(source["commit"], "611f74b1cc87388b48ff0e800de758defac54fea");
    assert_eq!(source["collector_rebuilt"], false);
    assert_eq!(source["runner_working_tree"], true);
    assert_eq!(data["scope"]["independent_of_first_host"], true);
    assert_eq!(data["scope"]["physical_linux_hosts"], 1);
    assert_eq!(data["scope"]["guest_nic"], false);
    assert_eq!(data["scope"]["real_kernel_bpf"], true);
    assert_eq!(data["scope"]["live_binding"], false);
    let packages = data["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 2);
    let mut products = BTreeSet::new();
    for (trial, format) in packages.iter().zip(["deb", "rpm"]) {
        assert_eq!(trial["format"], format);
        assert_eq!(trial["product"]["version"], "gewyvern 2.9.7");
        assert_eq!(trial["product"]["mode"], "installed");
        for digest in [&trial["package_sha256"], &trial["product"]["cli_sha256"]] {
            let hex = digest.as_str().unwrap();
            assert!(hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(products.insert(hex));
        }
        pressure(&trial["sustained"], 8_000, 4_800_000);
        pressure(&trial["forced_ring"], 80_000, 16_384);
        for row in trial["pipeline"].as_array().unwrap() {
            let name = row["case"].as_str().unwrap();
            assert!(row["blocked_load_ms"].as_u64().unwrap() >= 1_000);
            let pending = matches!(name, "stop" | "stop_pending" | "write_failure");
            assert_eq!(row.get("detach_observed_ms").is_some(), pending);
            if pending {
                assert!(row["detach_observed_ms"].as_u64().unwrap() < 1_000);
                assert_eq!(row["contender_after_detach"], "capture_scope_busy");
            }
            if matches!(name, "read_first" | "stop_pending") {
                let handoff = &row["handoff"];
                assert_eq!(handoff["stopped_before_release"], pending);
                assert_eq!(
                    handoff["terminal_ids_inclusive"],
                    serde_json::json!([65, 4160])
                );
                assert_eq!(handoff["terminal_facts"], 4096);
                let terminal = snapshot(&row["snapshot"]);
                assert_eq!(terminal.retained, 4160);
                if pending {
                    assert_eq!(handoff.get("running_cut_observed"), Some(&Value::Null));
                } else {
                    let first = snapshot(&handoff["running_cut_observed"]);
                    assert_eq!(first.run_id, terminal.run_id);
                    assert_eq!(first.state, CaptureState::Running);
                    assert_eq!(first.retained, 64);
                    assert!(!first.incomplete);
                }
            }
        }
    }
    let reader = &data["reader_replay"];
    assert_eq!(reader["daemon_started"], false);
    assert_eq!(reader["first_use_tested"], false);
    assert_eq!(reader["live_identity"], false);
    assert_eq!(reader["unbundled"]["installed"], false);
    assert_eq!(reader["unbundled"]["per_package"]["report_mismatches"], 0);
}

#[test]
fn installed_replay_covers_each_entrypoint_and_the_optional_helper_boundary() {
    let data = record();
    let reader = &data["reader_replay"]["installed"];
    let with = &reader["complete"];
    let without = &reader["without_evaluator"];
    assert_ne!(with["installation_id"], without["installation_id"]);
    assert_eq!(
        with["sha256"]["cli/bin/leserpent"],
        without["sha256"]["cli/bin/leserpent"]
    );
    for (layout, expected) in [(with, true), (without, false)] {
        assert_eq!(layout["version"], "2.9.7");
        assert_eq!(layout["signature"], "adhoc");
        assert_eq!(layout["strict_verify"], true);
        assert_eq!(layout["evaluator"], expected);
        let binaries = &layout["sha256"];
        for path in [
            "Applications/Leserpent.app/Contents/MacOS/Leserpent.Avalonia",
            "Applications/Leserpent.app/Contents/MacOS/leserpentd",
            "cli/bin/leserpent",
        ] {
            assert_eq!(binaries[path].as_str().unwrap().len(), 64);
        }
        for path in [
            "cli/bin/leserpent-lese",
            "Applications/Leserpent.app/Contents/MacOS/leserpent-lese",
        ] {
            assert_eq!(binaries.get(path).is_some(), expected);
        }
    }
    let runs = reader["results"].as_array().unwrap();
    assert_eq!(runs.len(), 8);
    let counts = &reader["per_invocation"];
    let windows = 1 + 2 * (2 + 1); // earlier six, two archived packages and one raw package
    let terminals = 6 + 2 * 8 + 8;
    assert_eq!(counts["windows"], windows);
    assert_eq!(counts["terminal_snapshots"], terminals);
    assert_eq!(counts["review_attempts"], terminals);
    assert_eq!(counts["plain"], terminals + 3 * windows);
    assert_eq!(counts["comparisons"], 2 * terminals + 3 * windows);
    assert_eq!(counts["missing_sides"], windows);
    assert_eq!(counts["report_mismatches"], 0);
    assert_eq!(counts["complete_review_status"], "verified");
    assert_eq!(counts["complete_review_exit"], 3);
    assert_eq!(counts["without_evaluator_review_status"], "unavailable");
    assert_eq!(counts["without_evaluator_review_exit"], 2);
    for layout in ["complete", "without_evaluator"] {
        for format in ["deb", "rpm"] {
            for (entry, warnings) in [
                ("versioned_installer_launcher", windows),
                ("resolved_release_executable", 0),
            ] {
                let run = runs
                    .iter()
                    .find(|r| {
                        r["layout"] == layout
                            && r["raw_suite"] == format
                            && r["entrypoint"] == entry
                    })
                    .unwrap();
                assert_eq!(run["passed"], true);
                assert_eq!(run["file_extension_warnings"], warnings);
            }
        }
    }
}
