//! Replay redacted Linux terminal statuses through the user's saved comparison.
use super::*;
use std::fs;

fn replay(review: bool) {
    let record: Value = serde_json::from_str(include_str!(
        "../../../../project/status/evidence/gewyvern_publication_20261229.json"
    ))
    .unwrap();
    let dir = std::env::temp_dir().join(format!(
        "leserpent-publication-{}-{review}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("status.json");
    let inputs = [
        "local/control",
        "docs/examples/dns-saved-a.json",
        "local/replay",
        path.to_str().unwrap(),
    ];
    let mut args = inputs.to_vec();
    if review {
        args.extend(["--lese-harness", "timeline"]);
    }
    // Change the run behind one selector and path, then return to the first
    // record. A clean status still supplies no event span.
    let cases = record["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 6);
    for case in cases.iter().chain([&cases[0]]) {
        let (status, gap, assessment) = match case["case"].as_str().unwrap() {
            "service_api_sigterm_and_exclusion" | "same_path_restart" => {
                ("accounted", "status_only", "unknown_span")
            }
            "forced_ring" | "resume" | "stop" => ("incomplete", "incomplete", "gaps"),
            "write_failure" => ("failed", "failed", "gaps"),
            other => panic!("unknown case {other}"),
        };
        let snapshot = &case["snapshot"];
        fs::write(&path, snapshot.to_string()).unwrap();
        let out = run(&args);
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(out.stderr.is_empty());
        let mut report: Value = serde_json::from_slice(&out.stdout).unwrap();
        if review {
            let visit = report
                .as_object_mut()
                .unwrap()
                .remove("lese_harness")
                .unwrap();
            assert_eq!(visit["status"], "verified");
            assert_eq!(visit["observations"], 1);
            let plain = run(&inputs);
            assert_eq!(plain.status.code(), Some(3));
            assert_eq!(
                report,
                serde_json::from_slice::<Value>(&plain.stdout).unwrap()
            );
        }
        assert_eq!(report["assessment"], assessment);
        assert_eq!(report["left"]["status"], "accounted");
        assert_eq!(report["right"]["status"], status);
        assert_eq!(report["timeline"]["right_gap"], gap);
        assert_eq!(report["timeline"]["reported"], "unavailable");
        assert_eq!(report["timeline"]["causality"], "not_established");
        let capture = &report["right"]["capture"];
        assert!(capture["facts"].is_null());
        for field in [
            "run_id",
            "state",
            "kernel",
            "received",
            "retained",
            "userspace_dropped",
            "decode_rejected",
            "final_accounted",
            "incomplete",
        ] {
            assert_eq!(capture[field], snapshot[field], "{field}");
        }
        assert!(!report.to_string().contains("/sys/"));
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn final_accounting_is_not_success_or_a_timeline() {
    replay(false);
}

#[test]
#[ignore = "requires the standalone leserpent-lese binary alongside leserpent"]
fn verifying_the_read_does_not_promote_a_failed_or_incomplete_publication() {
    replay(true);
}
