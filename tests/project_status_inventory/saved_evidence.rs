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
fn portable_protocol_reviews_keep_the_reader_catalog_and_the_timeline_distinct() {
    use gewyvern_evidence::review::{PROTOCOLS, Review};
    let tensor = StatusCatalog::load(default_catalog_path()).unwrap();
    let reader = cell(&tensor, "gewyvern-core/saved-evidence/offline-diagnosis");
    let desktop = cell(&tensor, "leserpent-2/saved-evidence/capture-comparison");
    let gui = cell(
        &tensor,
        "leserpent-2/ui-renderers/frontend-functional-parity",
    );
    let proof = "project/status/evidence/leserpent_protocol_review_20270101.json";
    for c in [reader, desktop, gui] {
        assert!(owns(c, proof), "{}", c.id);
    }
    assert_eq!(PROTOCOLS, READERS.iter().map(|r| r.0).collect::<Vec<_>>());
    for path in [
        "src/evidence/review.rs",
        "src/main/evidence_cli/output/review.rs",
        "tests/machine_error_contract_tdd/review.rs",
    ] {
        assert!(owns(reader, path), "{path}");
    }
    for entry in [
        "leserpent evidence review",
        "leserpent evidence diagnose",
        "review-protocol-v1",
    ] {
        assert!(desktop.contract.surfaces.iter().any(|s| s == entry));
    }
    for path in [
        "crates/leserpent-protocol/src/saved_evidence/protocol_review.rs",
        "crates/leserpent-cli/src/main/protocol_review.rs",
        "crates/leserpent-cli/tests/protocol_review.rs",
        "crates/leserpentd/tests/protocol_review.rs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/ProtocolReviewClient.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Protocol.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.ProtocolRead.cs",
        "docs/examples/dns-review.json",
        "docs/leserpent-protocol-review.md",
    ] {
        assert!(owns(desktop, path), "{path}");
    }
    let saved = Review::decode(include_bytes!("../../docs/examples/dns-review.json")).unwrap();
    let fresh = Command::new(env!("CARGO_BIN_EXE_gewyvern"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "evidence",
            "dns",
            "--udp",
            "docs/fixtures/dns-evidence-repeats-synthetic.json",
            "--client-completed",
            "1",
            "--client-timeouts",
            "1",
            "--client-retransmissions",
            "1",
            "--review-json",
        ])
        .output()
        .unwrap();
    assert_eq!(fresh.status.code(), Some(3));
    assert!(fresh.stderr.is_empty());
    assert_eq!(Review::decode(&fresh.stdout).unwrap(), saved);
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
                let compact = Command::new(env!("CARGO_BIN_EXE_gewyvern"))
                    .current_dir(env!("CARGO_MANIFEST_DIR"))
                    .args(["evidence", reader, input, &file, "--review-json"])
                    .output()
                    .unwrap();
                assert_eq!(compact.status.code(), Some(code), "{file}");
                assert!(compact.stderr.is_empty(), "{file}");
                let summary = gewyvern_evidence::review::Review::decode(&compact.stdout).unwrap();
                assert_eq!(&summary.protocol, reader, "{file}");
                assert_eq!(summary.evidence, summary.assessment, "{file}");
                assert_eq!(
                    serde_json::to_value(summary.assessment).unwrap(),
                    verdict,
                    "{file}"
                );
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
    for surface in [
        "window-only-previous-summary",
        "fresh-comparison-and-local-readback",
        "window-scoped-dependency-checks",
        "local-timeline-work-v1",
        "opt-in-restart-checkpoint-v1",
        "revalidate-before-continuing",
        "operator-takeover-and-fresh-hand-back",
    ] {
        assert!(compare.contract.surfaces.iter().any(|s| s == surface));
    }
    for path in [
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Layout.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.LayoutProbe.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Explanation.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.ExplanationProbe.cs",
        "project/status/evidence/leserpent_review_reasons_20261230.json",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Keyboard.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.KeyboardProbe.cs",
        "project/status/evidence/leserpent_desktop_ergonomics_20261230.json",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Handoff.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.HandoffProbe.cs",
        "project/status/evidence/leserpent_hub_handoff_20261230.json",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelineChecks.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Continuation.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.ContinuationProbe.cs",
        "project/status/evidence/leserpent_timeline_continuation_20261230.json",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelineReview.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/TimelineReviewStore.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Restart.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.RestartProbe.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.CheckpointRaceProbe.cs",
        "crates/leserpent-cli/tests/live_evidence/restart.rs",
        "project/status/evidence/leserpent_timeline_restart_20261230.json",
        "project/status/evidence/leserpent_review_checkpoint_races_20270101.json",
        "tests/project_status_inventory/timeline_restart.rs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Takeover.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.TakeoverProbe.cs",
        "crates/leserpent-cli/tests/live_evidence/takeover.rs",
        "project/status/evidence/leserpent_timeline_takeover_20261230.json",
        "crates/leserpent-cli/tests/live_evidence/publication.rs",
    ] {
        assert!(owns(compare, path), "{path}");
    }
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
        "pending-only-timeline-card",
        "fixed-local-row-continuation",
        "retire-proposal-on-takeover",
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
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Continuation.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.ContinuationProbe.cs",
        "project/status/evidence/leserpent_timeline_continuation_20261230.json",
        "project/status/evidence/leserpent_timeline_restart_20261230.json",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Takeover.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.TakeoverPlannerProbe.cs",
        "project/status/evidence/leserpent_timeline_takeover_20261230.json",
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
        "crates/leserpent-cli/tests/support/private_dir.rs",
        "crates/leserpent-cli/tests/live_evidence/pair.rs",
        "crates/leserpent-cli/tests/live_evidence/same_name.rs",
        "crates/leserpent-cli/tests/live_evidence/restart_live.rs",
        "project/status/evidence/leserpent_timeline_restart_20261230.json",
        "project/status/evidence/leserpent_timeline_takeover_20261230.json",
        "crates/leserpent-cli/tests/live_evidence/timeline.rs",
        "crates/leserpent-cli/tests/live_evidence/process.rs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.PairProbe.cs",
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Timeline.cs",
        "project/status/evidence/leserpent_capture_pair_20261227.json",
        "project/status/evidence/leserpent_timeline_pair_20261227.json",
        "project/status/evidence/leserpent_collector_timeline_20261227.json",
        "project/status/evidence/leserpent_independent_pair_20261230.json",
        "tests/project_status_inventory/independent_pair.rs",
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
    assert!(live.next_gate.contains("Codex Cloud"));
    assert!(live.next_gate.contains("physical hosts"));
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
fn local_handoff_record_separates_same_version_builds_and_tracks_the_active_launcher() {
    let proof: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_hub_handoff_20261230.json"
    ))
    .unwrap();
    assert_eq!(
        proof["cell"],
        "leserpent-2/saved-evidence/capture-comparison"
    );
    assert_eq!(proof["status"], "local_working_tree");
    for field in ["install_id", "desktop_sha256", "stdout_sha256"] {
        for name in ["baseline", "working_tree"] {
            assert!(!proof[name][field].as_str().unwrap().is_empty());
        }
        assert_ne!(proof["baseline"][field], proof["working_tree"][field]);
    }
    let version = |build: &str| {
        proof[build]["install_id"]
            .as_str()
            .unwrap()
            .rsplit_once('-')
            .unwrap()
            .0
    };
    assert_eq!(version("baseline"), version("working_tree"));
    let cycle = proof["cycle"].as_array().unwrap();
    assert_eq!(cycle.len(), 4);
    let mut previous = Value::Null;
    for (i, step) in cycle.iter().enumerate() {
        assert_eq!(step["action"], if i < 2 { "install" } else { "rollback" });
        assert_eq!(step["previous"], previous);
        let name = step["current"].as_str().unwrap();
        assert_eq!(
            name,
            if i % 2 == 0 {
                "baseline"
            } else {
                "working_tree"
            }
        );
        assert_eq!(step["resolved_install_id"], proof[name]["install_id"]);
        assert_eq!(step["stdout_sha256"], proof[name]["stdout_sha256"]);
        assert_eq!(proof[name]["handoff_marker"], i % 2 == 1);
        assert_eq!(step["stderr_bytes"], 0);
        previous = step["current"].clone();
    }
    let replay = &proof["packaged_replay"];
    let inputs = replay["inputs_per_layout"].as_u64().unwrap();
    assert_eq!(replay["combined_attempts_per_layout"], inputs);
    assert_eq!(
        replay["ordinary_comparisons_per_layout"],
        inputs + 3 * replay["windows_per_layout"].as_u64().unwrap()
    );
}

#[test]
fn continuation_record_preserves_the_span_not_the_old_assessment_or_receipt() {
    let proof: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_timeline_continuation_20261230.json"
    ))
    .unwrap();
    assert_eq!(proof["status"], "local_working_tree");
    let launch = &proof["launch"];
    assert_eq!(launch["launcher_stdout_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(
        launch["launcher_stdout_sha256"],
        launch["resolved_stdout_sha256"]
    );
    assert_eq!(launch["launcher_stderr_bytes"], 0);
    assert_eq!(launch["resolved_stderr_bytes"], 0);

    let endpoints = |sample: &str| {
        let source: Value = serde_json::from_str(sample).unwrap();
        let facts = source["facts"].as_array().unwrap();
        let time = |i: usize| facts[i]["ts_ms"].as_u64().unwrap();
        (time(0), time(facts.len() - 1))
    };
    let (a0, a1) = endpoints(include_str!("../../docs/examples/dns-saved-a.json"));
    let (b0, b1) = endpoints(include_str!("../../docs/examples/dns-saved-b.json"));
    let overlap = a1.min(b1) - a0.max(b0);
    let results = proof["cli"]["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    for (index, cutoff) in [a1, a1 + 1, b1 + 1].into_iter().enumerate() {
        let result = &results[index];
        assert_eq!(result["since_ms"], cutoff);
        assert_eq!(result["exit"], if cutoff > a1 { 3 } else { 0 });
        let timeline = &result["timeline"];
        assert_eq!(timeline["overlap_ms"], overlap);
        assert_eq!(timeline["causality"], "not_established");
        for (key, last) in [("left_gap", a1), ("right_gap", b1)] {
            assert_eq!(
                timeline[key].as_str(),
                (cutoff > last).then_some("before_cutoff")
            );
        }
    }
    let change = &proof["hub"]["cutoff_change"];
    assert_eq!(change["from_ms"], a1);
    assert_eq!(change["to_ms"], a1 + 1);
    assert_eq!(change["overlap_ms"], overlap);
    assert_ne!(results[0]["assessment"], results[1]["assessment"]);
    assert_ne!(results[0]["rule_status"], results[1]["rule_status"]);
    assert_eq!(change["assessment"], results[1]["assessment"]);
    assert_eq!(change["rule_status"], results[1]["rule_status"]);
    assert_eq!(
        change["still_supported"],
        serde_json::json!(["timeline.recorded"])
    );
    assert_eq!(change["pending"], serde_json::json!(["timeline.gap_a"]));
    assert_eq!(change["checked_now_after_continue"], change["pending"]);
    assert_eq!(change["whole_receipt"], false);
    let partial = &proof["hub"]["two_gaps"];
    assert_eq!(partial["checked_before_cancel"], change["pending"]);
    assert_eq!(
        partial["remaining_after_cancel"],
        serde_json::json!(["timeline.gap_b"])
    );
    assert_eq!(
        partial["successful_retry"],
        partial["remaining_after_cancel"]
    );
}

#[test]
fn takeover_requires_a_fresh_read_not_a_replayed_visit() {
    use serde_json::json;
    let proof: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_timeline_takeover_20261230.json"
    ))
    .unwrap();
    assert_eq!(proof["status"], "local_working_tree");
    assert_eq!(proof["launch"]["stderr_bytes"], 0);
    assert_eq!(
        proof["launch"]["same_output_as_managed_and_native_direct"],
        true
    );
    let review = &proof["review"];
    for flag in [
        "auto_resume_after_close",
        "authority_restored",
        "late_receipt_credited",
    ] {
        assert_eq!(review[flag], false, "{flag}");
    }
    for count in [
        "model_requests_on_hand_back",
        "checks_after_first_missing_receipt",
        "manual_comparison_checks",
        "exit_without_running_checks",
    ] {
        assert_eq!(review[count], 0, "{count}");
    }

    // These are the same files used by the earlier edit trial. Changing
    // ownership, unlike changing the source, cannot alter their time span.
    let earlier: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_timeline_continuation_20261230.json"
    ))
    .unwrap();
    let edit = &earlier["hub"]["cutoff_change"];
    let saved = &proof["saved"];
    assert_eq!(saved["since_ms"], edit["to_ms"]);
    assert_eq!(saved["overlap_ms"], edit["overlap_ms"]);
    assert_eq!(saved["confirmed_interval_kept"], edit["still_supported"]);
    assert_eq!(saved["confirmed_interval_checked_now"], edit["pending"]);
    assert_eq!(saved["reopened_pending"], edit["pending"]);
    let both = json!(["timeline.recorded", "timeline.gap_a"]);
    assert_eq!(saved["unconfirmed_interval_checked_now"], both);
    assert_eq!(saved["changed_b_same_interval_checked_now"], both);
    assert_eq!(saved["second_takeover_kept"], both);
    assert_eq!(
        saved["second_hand_back_checked_now"],
        json!(["timeline.gap_b"])
    );
    assert_eq!(saved["missing_a_removed"], json!(["timeline.recorded"]));

    let clock = &proof["clock"];
    assert_eq!(clock["before"], json!([10, 10]));
    assert_eq!(clock["after_late_receipt"], clock["before"]);
    assert_eq!(clock["after_hand_back"], json!([15, 15]));
    assert_eq!(clock["still_supported"], saved["confirmed_interval_kept"]);
    assert_eq!(clock["pending_at_takeover"], json!(["timeline.clock"]));
    assert_eq!(clock["checked_now"], clock["pending_at_takeover"]);
}

fn publication_record() -> Value {
    serde_json::from_str(include_str!(
        "../../project/status/evidence/gewyvern_publication_20261229.json"
    ))
    .unwrap()
}

#[test]
fn a_terminal_export_is_not_a_history_of_both_nonempty_windows() {
    let data = publication_record();
    let proof = &data["nonempty_handoff"];
    let source = &data["source"];
    assert_eq!(proof["collector_sha256"], source["collector_sha256"]);
    assert_eq!(proof["engine_sha256"], source["gate_engine_sha256"]);
    assert_ne!(proof["runner_sha256"], source["gate_runner_sha256"]);
    assert_eq!(proof["window_ms"], 3_000);
    assert_eq!(proof["max_facts"], 4_096);
    assert_eq!(proof["ring_kib"], 256);
    let previous = &proof["excluded_probe"];
    assert_eq!(previous["attempts"], 2);
    assert_eq!(previous["test_exit"], 101);
    assert_ne!(previous["runner_sha256"], proof["runner_sha256"]);
    let trials = proof["trials"].as_array().unwrap();
    assert_eq!(trials.len(), 3);
    for (trial, cpus) in trials.iter().zip([4, 4, 2]) {
        assert_eq!(trial["vcpu"], cpus);
        let first = &trial["read_first"];
        let pending = &trial["stop_pending"];
        assert_eq!(first["first_ids_inclusive"], serde_json::json!([1, 64]));
        assert_eq!(pending.get("first_ids_inclusive"), Some(&Value::Null));
        assert_eq!(pending["contender_after_detach"], "capture_scope_busy");
        for observation in [first, pending] {
            assert!(observation["blocked_load_ms"].as_u64().unwrap() >= 1_000);
            let ids = &observation["terminal_ids_inclusive"];
            assert_eq!(ids, &serde_json::json!([65, 4160]));
            assert_eq!(observation["terminal_facts"], proof["max_facts"]);
            assert_eq!(observation["retained"], ids[1]);
            assert_eq!(observation["matched"], 8_064);
            assert_eq!(observation["userspace_dropped"], 3_904);
            assert_eq!(observation["ring_dropped"], 0);
            assert_eq!(observation["exit"], 3);
        }
    }
}

#[test]
fn terminal_accounting_reaches_the_saved_reader_without_claiming_live_identity() {
    use gewyvern_capture_contract::{CaptureSnapshot, CaptureState};

    let tensor = StatusCatalog::load(default_catalog_path()).unwrap();
    let producer = cell(&tensor, "gewyvern-core/linux-ebpf/bounded-udp-publication");
    let reader = cell(&tensor, "leserpent-2/saved-evidence/capture-comparison");
    let live = cell(
        &tensor,
        "leserpent-2/effect-adapters/source-bound-comparison",
    );
    let record = "project/status/evidence/gewyvern_publication_20261229.json";
    assert!(owns(producer, record) && owns(reader, record) && !owns(live, record));
    assert_eq!(producer.lifecycle, Lifecycle::Current);
    assert_eq!(producer.priority, Priority::Active);
    assert_eq!(producer.maturity, Maturity::Stabilizing);
    assert_eq!(producer.completion, 100);
    assert_eq!(reader.maturity, Maturity::Stabilizing);
    assert_eq!(reader.completion, 100);
    assert_eq!(live.lifecycle, Lifecycle::Target);
    assert_eq!(live.completion, 75);
    for path in [
        "project/status/evidence/gewyvern_publication_installed_20261230.json",
        "crates/leserpent-cli/tests/support/publication.rs",
        "tests/project_status_inventory/installed_publication.rs",
    ] {
        assert!(owns(producer, path) && owns(reader, path) && !owns(live, path));
    }
    for path in [
        "tests/production_capture_linux_tdd/product.rs",
        "docs/fixtures/gewyvern_capture_pipeline_linux_arm64_20261229.json",
        "tests/native_validation_harness_tdd/capture_pressure_pipeline.rs",
    ] {
        assert!(owns(producer, path) && !owns(reader, path) && !owns(live, path));
    }
    assert!(!reader.depends_on.contains(&producer.id));
    for owner in [reader, producer] {
        for path in [
            "crates/leserpent-cli/tests/saved_evidence/publication.rs",
            "crates/leserpent-cli/tests/live_evidence/publication.rs",
        ] {
            assert!(owns(owner, path));
        }
        assert!(
            owner
                .depends_on
                .iter()
                .any(|d| d == "shared-foundation/capture-contract/udp-snapshot-accounting")
        );
    }
    let data = publication_record();
    assert_eq!(data["source"]["working_tree"], true);
    assert_eq!(data["source"]["release_artifact"], false);
    assert_eq!(data["scope"]["live_binding"], false);
    assert_eq!(data["scope"]["real_kernel_bpf"], true);
    assert_eq!(data["scope"]["physical_hosts"], 1);
    assert_eq!(data["catalog_restart"]["running_and_archive_agree"], true);
    assert_eq!(data["catalog_restart"]["new_run_id"], true);
    let replay = &data["reader_replay"];
    assert_eq!(replay["installed"], false);
    assert_eq!(replay["daemon_started"], false);
    assert_eq!(replay["live_identity"], false);
    assert_eq!(replay["first_use_tested"], false);
    let cases = data["cases"].as_array().unwrap();
    let window = &replay["window"];
    assert_eq!(window["reviewed"], cases.len());
    assert_eq!(window["plain"], cases.len() + 3);
    assert_eq!(window["final_trial_comparisons"], 2 * cases.len() + 3);
    assert_eq!(window["report_mismatches"], 0);
    assert_eq!(window["restored_overlap_ms"], window["initial_overlap_ms"]);
    assert_eq!(window["clean_status"], "unknown_span/status_only");
    assert_eq!(window["missing_file"], "gaps/missing/no_capture");
    let absent = &replay["without_evaluator"];
    assert_eq!(absent["plain_pairs"], window["plain"]);
    assert_eq!(absent["explicit_unavailable"], window["plain"]);
    assert_eq!(absent["explicit_exit"], 2);
    assert_eq!(absent["comparison_preserved"], true);
    let recovery = &replay["evaluator_recovery"];
    assert_eq!(recovery["windows"], 1);
    assert_eq!(recovery["comparisons"], 5);
    assert_eq!(recovery["plain"], 2);
    assert_eq!(recovery["review_verified"], 1);
    assert_eq!(recovery["review_unavailable"], 2);
    assert_eq!(recovery["unavailable_cli_exit"], 2);
    assert_eq!(recovery["verified_cli_exit"], 0);
    assert_eq!(recovery["report_preserved"], true);
    assert_eq!(recovery["stale_success"], false);
    let changed = &replay["reselection"];
    assert_eq!(changed["entry"], "--verify-saved-evidence-window");
    assert_eq!(changed["sessions"], 3);
    for when in ["release_while_b_missing", "release_after_same_b_restored"] {
        assert_eq!(changed[when], changed["sessions"]);
    }
    assert_eq!(changed["valid_late_receipts"], 6);
    assert_eq!(changed["fresh_reviews"], changed["valid_late_receipts"]);
    assert_eq!(changed["stale_commits"], 0);
    assert_ne!(
        changed["sha256"]["Leserpent.Avalonia.dll"],
        replay["sha256"]["Leserpent.Avalonia.dll"]
    );
    let mut runs = BTreeSet::new();
    let expected = [
        ("service_api_sigterm_and_exclusion", 800, 800, 0, 0),
        ("forced_ring", 176_384, 161_092, 15_292, 3),
        ("resume", 12_000, 8_096, 0, 3),
        ("stop", 8_000, 4_096, 0, 3),
        ("write_failure", 8_000, 4_096, 0, 1),
        ("same_path_restart", 64, 64, 0, 0),
    ];
    assert_eq!(cases.len(), expected.len());
    for (case, (name, matched, retained, ring, exit)) in cases.iter().zip(expected) {
        assert_eq!(case["case"], name);
        assert_eq!(case["exit_code"], exit);
        let s: CaptureSnapshot = serde_json::from_value(case["snapshot"].clone()).unwrap();
        assert!(s.final_accounted && s.valid_accounting() && s.reconciles());
        assert!(runs.insert(s.run_id));
        assert_eq!(
            (s.kernel.matched, s.retained, s.kernel.ring_dropped),
            (matched, retained, ring)
        );
        assert_eq!(s.state == CaptureState::Failed, exit == 1);
        assert_eq!(s.incomplete, exit != 0);
        assert_eq!(s.decode_rejected, 0);
        if matches!(name, "resume" | "stop" | "write_failure") {
            assert!(case["blocked_load_ms"].as_u64().unwrap() >= 1_000);
            assert_eq!(s.userspace_dropped, 3_904);
        }
        if matches!(name, "stop" | "write_failure") {
            assert_eq!(case["contender_after_detach"], "capture_scope_busy");
        }
    }
    let (failed, fresh) = (&cases[4], &cases[5]);
    assert_eq!(fresh["after"], failed["case"]);
    for key in ["cgroup", "udp_port"] {
        assert_eq!(failed["snapshot"][key], fresh["snapshot"][key]);
    }
    assert_eq!(fresh["snapshot"]["userspace_dropped"], "0");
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
