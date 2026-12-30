//! Saved terminal statuses only. The producer exit and the comparison exit differ.
use leserpent_protocol::saved_evidence::CaptureSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, env, fs, path::Path};

#[derive(Deserialize)]
pub(super) struct Case {
    case: String,
    exit_code: u8,
    pub(super) snapshot: Value,
}

pub(super) fn installed_record() -> Value {
    let record: Value = serde_json::from_slice(include_bytes!(
        "../../../../project/status/evidence/gewyvern_publication_installed_20261230.json"
    ))
    .unwrap();
    assert_eq!(record["schema_version"], 1);
    assert_eq!(record["packages"].as_array().unwrap().len(), 2);
    record
}

pub(super) fn load() -> Vec<Vec<Case>> {
    let original: Value = serde_json::from_slice(include_bytes!(
        "../../../../project/status/evidence/gewyvern_publication_20261229.json"
    ))
    .unwrap();
    assert_eq!(original["schema_version"], 1);
    let cases = Vec::<Case>::deserialize(&original["cases"]).unwrap();
    validate(&cases, false);
    let mut batches = vec![cases];
    for trial in installed_record()["packages"].as_array().unwrap() {
        add_trial(&mut batches, trial);
    }
    if let Some(path) = env::var_os("LESERPENT_PUBLICATION_REPLAY") {
        add_trial(&mut batches, &read_trials(Path::new(&path)));
    }
    batches
}

fn add_trial(batches: &mut Vec<Vec<Case>>, trial: &Value) {
    // The shipped probe accepts 16 commands including quit. Keep failed -> fresh
    // together, and use a second window for the nonempty first-cut pair.
    let (primary, handoff): (Vec<_>, Vec<_>) = installed(trial)
        .into_iter()
        .partition(|c| !matches!(c.case.as_str(), "read_first" | "stop_pending"));
    batches.extend([primary, handoff]);
}

// Consume the producer's actual files, without a hand-authored verdict or run ID.
pub(super) fn read_trials(root: &Path) -> Value {
    assert!(
        root.is_absolute() && root.is_dir(),
        "LESERPENT_PUBLICATION_REPLAY must name an absolute directory"
    );
    let read = |group: &str, file: &str| -> Value {
        let path = root.join(group).join(file);
        assert!(path.is_file(), "missing replay file: {}", path.display());
        serde_json::from_slice(&fs::read(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let mut trial = json!({
        "product": read("pipeline", "product.json"),
        "pipeline": read("pipeline", "summary.json"),
    });
    for group in ["sustained", "forced_ring"] {
        assert_eq!(
            read(group, "product.json"),
            trial["product"],
            "{group}: mixed products"
        );
        trial[group] = read(group, "summary.json");
    }
    trial
}

pub(super) fn installed(trial: &Value) -> Vec<Case> {
    let product = &trial["product"];
    assert_eq!(product["mode"], "installed");
    assert_eq!(product["entry"], "dns/udp");
    assert_eq!(product["cli"], "/usr/bin/gewyvern");
    assert_eq!(product["registry"], "/usr/share/gewyvern/protocols");
    assert!(
        product["version"]
            .as_str()
            .unwrap()
            .starts_with("gewyvern ")
    );
    let pin = product["cli_sha256"].as_str().unwrap();
    assert!(pin.len() == 64 && pin.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    let mut cases = Vec::new();
    for group in ["sustained", "forced_ring"] {
        let summary = &trial[group];
        assert_eq!(summary["schema_version"], 1);
        assert_eq!(summary["mode"], "continuous-cli-pressure");
        assert_eq!(summary["template_id"], "dns_udp_process");
        assert_eq!(summary["api"], group == "sustained");
        assert_eq!(summary["detached"], true);
        cases.push(Case {
            case: group.into(),
            exit_code: u8::deserialize(&summary["exit_code"]).unwrap(),
            snapshot: summary["terminal"].clone(),
        });
    }
    for row in trial["pipeline"].as_array().unwrap() {
        let current = Case::deserialize(row).unwrap();
        let failed = current.case == "write_failure";
        cases.push(current);
        assert_eq!(row.get("same_path_restart").is_some(), failed);
        assert_eq!(row.get("same_path_restart_exit_code").is_some(), failed);
        if failed {
            cases.push(Case {
                case: "same_path_restart".into(),
                exit_code: u8::deserialize(&row["same_path_restart_exit_code"]).unwrap(),
                snapshot: row["same_path_restart"].clone(),
            });
        }
    }
    validate(&cases, true);
    cases
}

fn validate(cases: &[Case], installed: bool) {
    let mut names = HashSet::new();
    let mut runs = HashSet::new();
    for row in cases {
        let name = row.case.as_str();
        assert!(names.insert(name), "duplicate case {name}");
        let s = CaptureSnapshot::deserialize(&row.snapshot)
            .unwrap_or_else(|e| panic!("{name}: invalid snapshot: {e}"));
        assert_eq!(s.schema_version, 1, "{name}: snapshot schema_version");
        assert!(
            s.udp_port != 0 && !s.cgroup.trim().is_empty(),
            "{name}: missing scope"
        );
        assert!(!s.run_id.trim().is_empty(), "{name}: empty run_id");
        assert!(runs.insert(s.run_id), "{name}: duplicate run_id");
        assert!(s.final_accounted, "{name}: not final_accounted");
        // Check both boundaries independently of the reader's accounting predicate.
        let k = s.kernel;
        let (ring, user, rejected) = (k.ring_dropped, s.userspace_dropped, s.decode_rejected);
        assert_eq!(
            k.matched.checked_sub(ring),
            Some(s.received),
            "{name}: ring loss"
        );
        assert_eq!(
            s.received
                .checked_sub(user)
                .and_then(|n| n.checked_sub(rejected)),
            Some(s.retained),
            "{name}: userspace loss and decode rejections"
        );
        assert_eq!(
            [rejected, k.malformed, k.unsupported, k.no_cookie],
            [0; 4],
            "{name}"
        );
        let (matched, exit, expected_loss) = match name {
            "service_api_sigterm_and_exclusion" if !installed => (800, 0, ring == 0 && user == 0),
            "same_path_restart" => (64, 0, ring == 0 && user == 0),
            "write_failure" => (8_000, 1, user == 3_904 && ring == 0),
            "sustained" if installed => (4_816_000, 3, user > 0),
            "stop" => (8_000, 3, user == 3_904 && ring == 0),
            "resume" => (12_000, 3, user == 3_904 && ring == 0),
            "stop_pending" | "read_first" if installed => (8_064, 3, user == 3_904 && ring == 0),
            "forced_ring" => (176_384, 3, ring > 0 && user == 0),
            other => panic!("unknown case {other}"),
        };
        assert_eq!(k.matched, matched, "{name}: wrong load");
        assert!(
            expected_loss,
            "{name}: unexpected loss: ring={ring}, userspace={user}, decode={rejected}"
        );
        assert_eq!(row.exit_code, exit, "{name}: producer exit_code");
        assert_eq!(
            row.snapshot["state"],
            if exit == 1 { "failed" } else { "stopped" },
            "{name}: state"
        );
        assert_eq!(s.incomplete, exit != 0, "{name}: incomplete");
    }
    // Names are unique and restricted to the applicable set above.
    assert_eq!(cases.len(), if installed { 8 } else { 6 });
    let pair = cases
        .windows(2)
        .find(|p| p[0].case == "write_failure")
        .unwrap();
    assert_eq!(pair[1].case, "same_path_restart");
    for field in ["cgroup", "udp_port"] {
        assert_eq!(
            pair[0].snapshot[field], pair[1].snapshot[field],
            "restart changed {field}"
        );
    }
}

impl Case {
    pub(super) fn check_report(&self, report: &Value) {
        // Neither the snapshot flags nor the two readers define the expected verdict.
        let name = self.case.as_str();
        let (status, gap, assessment) = match name {
            "service_api_sigterm_and_exclusion" | "same_path_restart" => {
                ("accounted", "status_only", "unknown_span")
            }
            "write_failure" => ("failed", "failed", "gaps"),
            _ => ("incomplete", "incomplete", "gaps"),
        };
        assert_eq!(report["assessment"], assessment, "{name}");
        assert_eq!(report["left"]["status"], "accounted", "{name}");
        assert_eq!(report["right"]["status"], status, "{name}");
        let timeline = &report["timeline"];
        assert_eq!(timeline["right_gap"], gap, "{name}");
        assert_eq!(timeline["reported"], "unavailable", "{name}");
        assert_eq!(timeline["causality"], "not_established", "{name}");
        for field in ["left_gap", "overlap_ms", "separation_ms"] {
            assert_eq!(timeline.get(field), Some(&Value::Null), "{name}: {field}");
        }
        let capture = &report["right"]["capture"];
        assert_eq!(capture.get("facts"), Some(&Value::Null), "{name}: facts");
        for field in [
            "run_id",
            "udp_port",
            "state",
            "kernel",
            "received",
            "retained",
            "userspace_dropped",
            "decode_rejected",
            "final_accounted",
            "incomplete",
        ] {
            assert_eq!(capture[field], self.snapshot[field], "{name}: {field}");
        }
        assert!(!report.to_string().contains("/sys/"));
    }
}
