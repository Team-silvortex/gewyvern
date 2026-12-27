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
    assert!(owns(rules, "apps/leserpent-lese/Cargo.lock"));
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
