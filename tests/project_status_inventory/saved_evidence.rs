use std::collections::BTreeSet;
use std::process::Command;

use gewyvern::project_status::{
    ContractStability, EvidenceKind, EvidenceState, Lifecycle, Maturity, Priority, StatusCatalog,
    StatusCell, default_catalog_path,
};
use serde_json::Value;

#[path = "../../src/evidence/catalog.rs"]
mod catalog;

macro_rules! inventory {
    (readers $readers:tt policies { $($reader:ident $rules:ident $template:tt $cause:tt;)+ }) => {
        const READERS: &[(&str, &str)] = &[$((stringify!($reader), stringify!($rules))),+];
    };
}
catalog::readers!(inventory);

fn cell<'a>(tensor: &'a StatusCatalog, id: &str) -> &'a StatusCell {
    tensor
        .cells
        .iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("missing {id}"))
}

fn owns(cell: &StatusCell, path: &str) -> bool {
    cell.evidence
        .iter()
        .any(|e| e.path == path && e.state == EvidenceState::Present && e.inventory.is_none())
}

#[test]
fn each_reader_has_a_native_policy_and_a_separate_product_entry() {
    let tensor = StatusCatalog::load(default_catalog_path()).unwrap();
    let hosts = cell(&tensor, "gewyvern-core/saved-evidence/policy-hosts");
    let cli = cell(&tensor, "gewyvern-core/saved-evidence/offline-diagnosis");
    let bindings = cell(&tensor, "gewylang/compiler/transition-bindings");
    assert!(
        bindings
            .depends_on
            .iter()
            .all(|d| d.starts_with("gewylang/"))
    );
    assert!(hosts.depends_on.contains(&bindings.id));
    assert!(cli.depends_on.contains(&hosts.id));
    for c in [cli, hosts] {
        assert_eq!(c.contract.surfaces.len(), READERS.len());
        assert!(!c.depends_on.iter().any(|d| d.contains("/linux-ebpf/")));
    }
    for (i, &(reader, rules)) in READERS.iter().enumerate() {
        assert_eq!(
            hosts.contract.surfaces[i],
            format!("gewyvern-evidence-{reader}")
        );
        assert_eq!(cli.contract.surfaces[i], format!("evidence {reader}"));
        for file in [
            "Cargo.toml",
            "lib.rs",
            "policy.rs",
            &format!("{rules}.gewy"),
        ] {
            let path = format!("src/evidence/{reader}/{file}");
            assert!(owns(hosts, &path) && !owns(cli, &path), "{path}");
        }
        assert!(owns(cli, &format!("src/main/evidence_cli/{reader}.rs")));
        assert!(owns(cli, &format!("docs/{reader}-evidence.md")));
    }
    for adapter in [
        "dns",
        "grpc",
        "grpc/exchange",
        "grpc/input",
        "otlp",
        "otlp/transport",
    ] {
        let path = format!("src/evidence/{adapter}.rs");
        assert!(owns(cli, &path) && !owns(hosts, &path), "{path}");
    }
    let runtime = cell(
        &tensor,
        "gewyvern-core/runtime-evidence/evidence-reconstruction",
    );
    assert!(
        !runtime
            .evidence
            .iter()
            .any(|e| e.path.starts_with("src/evidence"))
    );
}

#[test]
fn saved_input_baseline_replays_each_verdict_not_just_totals() {
    let record: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/gewyvern_saved_evidence_20261227.json"
    ))
    .unwrap();
    let release = &record["release_check"];
    let baseline = &release["macos_arm64"]["standalone_cli_inputs"];
    let cases = baseline["cases"].as_object().unwrap();
    assert_eq!(release["linux_x86_64"]["policies_checked"], cases.len());
    let mut seen = BTreeSet::new();
    let mut counts = [0_usize; 2];
    for (reader, examples) in cases {
        assert!(READERS.iter().any(|(name, _)| name == reader));
        for (i, (verdict, code)) in [("observed", 0), ("gaps", 3)].into_iter().enumerate() {
            for case in examples[verdict].as_array().unwrap() {
                let case = case.as_str().unwrap();
                let file = format!("docs/fixtures/{reader}-evidence-{case}-synthetic.json");
                assert!(seen.insert(file.clone()), "repeated example: {file}");
                let input = match (reader.as_str(), case) {
                    ("dns", "udp") => "--udp",
                    ("dns", "tcp") => "--tcp",
                    _ => "--report",
                };
                let result = Command::new(env!("CARGO_BIN_EXE_gewyvern"))
                    .current_dir(env!("CARGO_MANIFEST_DIR"))
                    .args(["evidence", reader, input, &file, "--json"])
                    .output()
                    .unwrap();
                assert_eq!(result.status.code(), Some(code), "{file}");
                assert!(result.stderr.is_empty(), "{file}");
                let report: Value = serde_json::from_slice(&result.stdout).unwrap();
                assert_eq!(report["kind"], format!("{reader}_evidence"), "{file}");
                assert_eq!(report["assessment"], verdict, "{file}");
                counts[i] += 1;
            }
        }
    }
    assert_eq!(baseline["observed_exit_0"], counts[0]);
    assert_eq!(baseline["gaps_exit_3"], counts[1]);
    assert_eq!(baseline["unexpected"], 0);
}

#[test]
fn saved_comparison_and_optional_rules_do_not_certify_live_sources() {
    let tensor = StatusCatalog::load(default_catalog_path()).unwrap();
    let contract = cell(
        &tensor,
        "shared-foundation/capture-contract/udp-snapshot-accounting",
    );
    let compare = cell(&tensor, "leserpent-2/saved-evidence/capture-comparison");
    let rules = cell(&tensor, "leserpent-2/language-vm/read-only-rules");
    let live = cell(
        &tensor,
        "leserpent-2/effect-adapters/source-bound-comparison",
    );
    assert!(contract.depends_on.is_empty());
    assert!(compare.depends_on.contains(&contract.id));
    assert!(
        compare
            .depends_on
            .iter()
            .all(|d| d.starts_with("shared-foundation/"))
    );
    assert_eq!(
        rules.depends_on,
        ["leselang/release-assurance/pinned-native-foundation"]
    );
    for operation in [
        "harness-v1",
        "harness-card-v1",
        "harness-preflight-v1",
        "harness-execute-v1",
        "explicit-single-row-approval",
    ] {
        assert!(rules.contract.surfaces.iter().any(|s| s == operation));
    }
    for path in [
        "apps/leserpent-lese/Cargo.lock",
        "apps/leserpent-lese/src/harness.rs",
        "apps/leserpent-lese/src/harness/timeline.lese",
        "apps/leserpent-lese/src/harness/timeline.rs",
        "apps/leserpent-lese/src/harness/planner.rs",
        "apps/leserpent-lese/tests/hub/harness/planner.rs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelinePlanner.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/OpenAiTimelinePlanner.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelineKeyWindow.cs",
        "project/status/evidence/leserpent_timeline_planner_20261227.json",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Planner.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelinePlannerProbe.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.PlannerProbe.cs",
        "apps/leserpent-lese/tests/hub/harness.rs",
        "project/status/evidence/leserpent_collector_timeline_20261227.json",
        "crates/leserpent-protocol/src/saved_evidence/harness.rs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelineHarness.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Harness.cs",
    ] {
        assert!(owns(rules, path), "{path}");
    }
    let summary = tensor.summary(tensor.cells.len());
    for current in [compare, rules] {
        assert_eq!(current.lifecycle, Lifecycle::Current);
        assert!(
            summary
                .independently_usable
                .iter()
                .any(|c| c.id == current.id)
        );
    }
    assert_eq!(live.lifecycle, Lifecycle::Target);
    assert_eq!(live.priority, Priority::Active);
    assert_eq!(live.maturity, Maturity::Developing);
    assert_eq!(live.completion, 75);
    assert_eq!(live.contract.stability, ContractStability::Draft);
    for path in [
        "src/main/tests/api_capture_binding.rs",
        "crates/leserpent-adapters/src/gewyvern/capture/tests.rs",
        "crates/leserpent-protocol/src/saved_evidence/tests/bindings.rs",
        "crates/leserpent-cli/tests/saved_evidence/bindings.rs",
        "crates/leserpent-protocol/src/saved_evidence/session.rs",
        "crates/leserpent-protocol/src/saved_evidence/timeline.rs",
        "crates/leserpent-protocol/src/saved_evidence/tests/timeline.rs",
        "crates/leserpent-protocol/src/saved_evidence/tests/clock_replay.rs",
        "crates/leserpent-protocol/src/saved_evidence/tests/collector_replay.rs",
        "crates/leserpent-protocol/src/saved_evidence/tests/sessions.rs",
        "crates/leserpentd/src/capture.rs",
        "crates/leserpent-cli/src/evidence.rs",
        "crates/leserpent-cli/src/main/evidence.rs",
        "crates/leserpent-cli/tests/live_evidence.rs",
        "crates/leserpent-cli/tests/live_evidence/fixtures.rs",
        "crates/leserpent-cli/tests/live_evidence/pair.rs",
        "crates/leserpent-cli/tests/live_evidence/timeline.rs",
        "crates/leserpent-cli/tests/live_evidence/process.rs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.PairProbe.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Timeline.cs",
        "project/status/evidence/leserpent_capture_pair_20261227.json",
        "project/status/evidence/leserpent_timeline_pair_20261227.json",
        "project/status/evidence/leserpent_collector_timeline_20261227.json",
        "apps/leserpent-avalonia/src/Leserpent.RemoteClient/RemoteCaptureReader.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/HubEvidenceSessions.cs",
        "docs/examples/dns-binding-a.json",
        "docs/examples/dns-binding-b.json",
    ] {
        assert!(owns(live, path), "{path}");
    }
    assert!(
        live.evidence
            .iter()
            .all(|e| e.kind != EvidenceKind::Release)
    );
    assert!(live.next_gate.contains("authorized session"));
    assert!(live.next_gate.contains("independent-host"));
    assert!(!summary.independently_usable.iter().any(|c| c.id == live.id));
    assert!(summary.weakest.iter().any(|c| c.id == live.id));
    assert_eq!(
        tensor
            .coverage_requirements
            .iter()
            .filter(|r| r.cells.contains(&live.id))
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>(),
        ["proof-post-two-zero-source-bound-comparison"]
    );
}

#[test]
fn guest_clock_trials_do_not_certify_guest_collectors_or_causality() {
    let record: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_timeline_pair_20261227.json"
    ))
    .unwrap();
    assert_eq!(record["scope"]["physical_linux_hosts"], 1);
    assert_eq!(record["scope"]["guests_per_trial"], 2);
    assert_eq!(record["scope"]["guest_production_collectors"], false);
    assert_eq!(record["scope"]["independent_host_gate_passed"], false);
    assert_eq!(record["method"]["assessment"], "gaps");
    assert_eq!(record["method"]["cli_exit"], 3);
    assert_eq!(record["method"]["causality"], "not_established");
    let trials = record["trials"].as_array().unwrap();
    assert_eq!(trials.len(), 3);
    let mut total = 0;
    for trial in trials {
        let cases = trial["comparisons"].as_array().unwrap();
        assert_eq!(cases.len(), 8);
        total += cases.len();
        let before = &trial["reference_before_ms"];
        let after = &trial["reference_after_ms"];
        assert!(before[0].as_i64().unwrap() <= after[1].as_i64().unwrap());
        assert!(after[0].as_i64().unwrap() <= before[1].as_i64().unwrap());
    }
    assert_eq!(record["method"]["comparisons"], total);
}

#[test]
fn live_timeline_trials_keep_closed_windows_distinct_from_run_totals() {
    let record: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_collector_timeline_20261227.json"
    ))
    .unwrap();
    assert_eq!(record["scope"]["physical_linux_hosts"], 1);
    assert_eq!(record["scope"]["guests_per_trial"], 2);
    assert_eq!(record["scope"]["guest_production_collectors"], true);
    assert_eq!(record["scope"]["independent_host_gate_passed"], false);
    assert_eq!(record["method"]["assessment"], "gaps");
    assert_eq!(record["method"]["cli_exit"], 3);
    assert_eq!(record["method"]["causality"], "not_established");
    let trials = record["trials"].as_array().unwrap();
    let offsets: BTreeSet<_> = trials
        .iter()
        .map(|t| t["requested_b_seconds"].as_i64().unwrap())
        .collect();
    assert_eq!(offsets, BTreeSet::from([-8, 0, 8]));
    assert_eq!(trials.len(), 3);
    assert_eq!(record["method"]["comparisons"], trials.len() * 11);
    let probes = record["render_probe"]["trials"].as_array().unwrap();
    assert_eq!(probes.len(), 1);
    assert_eq!(probes[0]["requested_b_seconds"], 8);
    let harness = &record["harness_probe"];
    let visits = harness["trials"].as_array().unwrap();
    assert_eq!(harness["base_commit"], record["build"]["commit"]);
    assert_eq!(harness["comparisons"], 33);
    assert_eq!(visits.len(), trials.len());
    assert_eq!(
        visits
            .iter()
            .map(|t| t["requested_b_seconds"].as_i64().unwrap())
            .collect::<BTreeSet<_>>(),
        offsets
    );
    let plain = trials.iter().chain(probes).map(|trial| (trial, false));
    for (trial, reviewed) in plain.chain(visits.iter().map(|trial| (trial, true))) {
        let cases = trial["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 11);
        for sample in cases {
            assert_eq!(sample.get("receipt").is_some(), reviewed);
            if reviewed {
                let receipt = &sample["receipt"];
                assert_eq!(receipt.as_object().unwrap().len(), 6);
                assert_eq!(receipt["card"], "timeline");
                assert_eq!(receipt["action"], "observe");
                assert_eq!(receipt["status"], "verified");
                assert_eq!(receipt["effects"], 2);
                assert_eq!(receipt["observations"], 1);
                assert!(receipt["fuel_remaining"].as_u64().unwrap() < 10_000);
            }
        }
        let case = |name: &str| cases.iter().find(|c| c["case"] == name).unwrap();
        let before = &case("boundary_a")["b"];
        let after = &case("boundary_b")["b"];
        assert_eq!(before["window"], 0);
        assert!(before["retained"].as_u64().unwrap() > 0);
        assert_eq!(
            after["retained"].as_u64().unwrap() - before["retained"].as_u64().unwrap(),
            after["window"].as_u64().unwrap()
        );
        assert_eq!(case("b_empty")["a"], case("b_unavailable")["a"]);
        assert_eq!(case("b_empty")["right_gap"], "empty_window");
        assert_eq!(case("b_unavailable")["right_gap"], "no_capture");
        for name in ["limit_drop", "limit_next"] {
            assert_eq!(case(name)["b"]["userspace_dropped"], 16);
            assert_eq!(case(name)["right_gap"], "incomplete");
        }
        assert_eq!(case("restart")["b"]["userspace_dropped"], 0);
        assert_eq!(case("restart")["aligned"], "overlap");

        let terminal = trial["terminal"].as_array().unwrap();
        assert_eq!(terminal.len(), 4);
        let runs = [
            ("b_empty", "b"),
            ("limit_next", "b"),
            ("restart", "a"),
            ("restart", "b"),
        ];
        for (status, (name, side)) in terminal.iter().zip(runs) {
            let source = &case(name)[side];
            assert_eq!(status["side"], side);
            assert_eq!(status["stopped"], true);
            assert_eq!(status["final_accounted"], true);
            assert_eq!(status["matched"], source["matched"].to_string());
            assert_eq!(status["retained"], source["retained"].to_string());
            assert_eq!(status["dropped"], source["userspace_dropped"].to_string());
            assert_eq!(
                status["exit"],
                if source["userspace_dropped"] == 0 {
                    0
                } else {
                    3
                }
            );
        }
    }
}

#[test]
fn two_guest_session_evidence_does_not_claim_independent_hosts_or_stopped_windows() {
    let record: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_capture_pair_20261227.json"
    ))
    .unwrap();
    assert_eq!(record["scope"]["physical_linux_hosts"], 1);
    assert_eq!(record["scope"]["guests_per_trial"], 2);
    assert_eq!(record["scope"]["independent_host_gate_passed"], false);
    assert_eq!(
        record["scope"]["cloud_preflight"]["real_collector_run"],
        false
    );
    assert_eq!(record["method"]["assessment"], "gaps");
    assert_eq!(record["method"]["cli_exit"], 3);
    let mut reasons = BTreeSet::new();
    for trial in ["reconnect", "pending_read"] {
        let run = &record[trial];
        assert_eq!(run["same_projection"], true);
        let cases = run["cases"].as_array().unwrap();
        for case in cases {
            for side in [&case["a"], &case["b"]] {
                let session = side["session"].as_str().unwrap();
                reasons.insert(session);
                if session == "observed" {
                    assert_eq!(side["status"], "unconfirmed");
                    assert!(
                        side["window_facts"].as_u64().unwrap() <= side["matched"].as_u64().unwrap()
                    );
                } else {
                    assert!(side.get("window_facts").is_none() && side.get("matched").is_none());
                }
            }
        }
        for side in ["a", "b"] {
            let burst = record["method"][side]["exchanges_per_burst"]
                .as_u64()
                .unwrap()
                * 4;
            assert_eq!(cases[0][side]["window_facts"], burst);
            let final_run = run["terminal_checks"]
                .as_array()
                .unwrap()
                .iter()
                .rev()
                .find(|check| check["side"] == side)
                .unwrap();
            assert_eq!(final_run["matched"], final_run["retained"]);
            assert_eq!(cases.last().unwrap()[side]["matched"], final_run["matched"]);
        }
    }
    assert_eq!(
        reasons,
        BTreeSet::from([
            "observed",
            "generation_mismatch",
            "unavailable",
            "timed_out"
        ])
    );
}
