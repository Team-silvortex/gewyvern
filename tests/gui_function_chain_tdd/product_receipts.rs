use super::root;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

// Treat this as historical evidence, not permission to act or a claim that
// a future build still satisfies the controls. No live authority is needed.
#[test]
fn local_native_receipts_keep_user_decisions_separate_from_operation_results() {
    let path = root().join("project/status/evidence/leserpent_product_lese_20270101.json");
    let proof: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(proof["status"], "local_working_tree");
    let expected = BTreeMap::from([
        ("health", "ready"),
        ("runtime-unregistration-receipt", "present"),
        ("orchestra-plan-catalog", "catalog"),
        ("orchestra-history", "history"),
        ("leselang-export", "preview"),
        ("orchestra-run", "queued"),
        ("orchestra-cancel", "cancelled"),
        ("orchestra-retry", "queued"),
        ("orchestra-delete", "deleted"),
        ("runtime-register", "registered"),
        ("runtime-registration-update", "updated"),
        ("runtime-unregister", "unregistered"),
        ("rust-web-console", "session_created"),
    ]);
    let forms = [
        "reverse-daemon-bootstrap",
        "gewyvern-provision",
        "gewyvern-retire",
        "daemon-retire",
    ];
    let steps = &proof["ordered_receipts"];
    let mut applied = BTreeSet::new();
    let mut requested = BTreeSet::new();
    let mut cancelled = BTreeSet::new();
    let mut unknown = BTreeSet::new();
    let mut total = 0;
    for group in ["product", "guard", "form"] {
        for row in steps[group].as_array().unwrap() {
            total += 1;
            let id = row[0].as_str().unwrap();
            let status = row[1].as_str().unwrap();
            let outcome = row[2].as_str().unwrap();
            match status {
                "applied" if id == "runtime-unregistration-receipt" && outcome == "missing" => {}
                "applied" => {
                    assert_eq!(outcome, expected[id], "{id}");
                    applied.insert(id);
                }
                "requested" => {
                    assert_eq!(group, "form");
                    assert_eq!(outcome, "planned");
                    assert!(requested.insert(id));
                }
                _ => {
                    assert_eq!(outcome, "", "unexpected outcome: {row}");
                    if status == "cancelled" {
                        cancelled.insert(id);
                    }
                    if status == "unknown" {
                        unknown.insert(id);
                    }
                }
            }
        }
    }
    assert_eq!(applied, expected.keys().copied().collect());
    assert_eq!(total, 101);
    assert_eq!(requested, BTreeSet::from(forms));
    assert_eq!(
        unknown,
        BTreeSet::from([
            "orchestra-run",
            "reverse-daemon-bootstrap",
            "rust-web-console"
        ])
    );
    assert_eq!(cancelled.len(), 12);
    assert!(cancelled.is_superset(&requested));
    assert!(cancelled.is_subset(&applied.union(&requested).copied().collect()));
    for run in proof["builds"].as_array().unwrap() {
        assert_eq!(run["platform"], "NSWindow");
        assert_eq!(run["product_steps"], total);
        assert_eq!(run["desktop_actions"], 83);
        assert_eq!(run["layout_checks"], 64);
        assert_eq!(run["action_rows"], 32);
        assert_eq!(run["sample_identity"], true);
        assert!(run["minimum_fleet_height_dip"].as_f64().unwrap() > 0.0);
        assert_eq!(run["stdio_product"], 28);
        assert_eq!(run["stdio_review"], 27);
    }
    assert_eq!(proof["builds"].as_array().unwrap().len(), 3);
}
