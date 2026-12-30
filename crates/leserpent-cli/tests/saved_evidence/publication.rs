//! Replay redacted Linux terminal statuses through the user's saved comparison.
use super::*;
use std::fs;

#[path = "../support/publication.rs"]
mod replay_cases;

fn replay(review: bool) {
    let cases: Vec<_> = replay_cases::load().into_iter().flatten().collect();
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
    let mut left = None;
    for case in cases.iter().chain([&cases[0]]) {
        fs::write(&path, case.snapshot.to_string()).unwrap();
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
        case.check_report(&report);
        let initial = left.get_or_insert_with(|| report["left"].clone());
        assert_eq!(&report["left"], initial);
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

#[test]
fn can_replay_producer_files_but_not_a_mixture_of_packages() {
    let root = std::env::temp_dir().join(format!("lese-trials-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let record = replay_cases::installed_record();
    let first = &record["packages"][0];
    for group in ["pipeline", "sustained", "forced_ring"] {
        let dir = root.join(group);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("product.json"), first["product"].to_string()).unwrap();
        fs::write(dir.join("summary.json"), first[group].to_string()).unwrap();
    }
    let trial = replay_cases::read_trials(&root);
    assert_eq!(replay_cases::installed(&trial).len(), 8);
    fs::write(
        root.join("sustained/product.json"),
        record["packages"][1]["product"].to_string(),
    )
    .unwrap();
    let mixed = std::panic::catch_unwind(|| replay_cases::read_trials(&root));
    fs::remove_dir_all(root).unwrap();
    assert!(mixed.is_err());
}

#[test]
#[should_panic(expected = "duplicate run_id")]
fn a_clean_restart_cannot_reuse_the_failed_id() {
    let mut trial = replay_cases::installed_record()["packages"][0].take();
    let failed = trial["pipeline"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["case"] == "write_failure")
        .unwrap();
    failed["same_path_restart"]["run_id"] = failed["snapshot"]["run_id"].clone();
    replay_cases::installed(&trial);
}

#[test]
#[should_panic(expected = "stop: unexpected loss")]
fn moving_a_drop_to_the_wrong_stage_is_not_a_matching_report() {
    let mut trial = replay_cases::installed_record()["packages"][0].take();
    let stop = trial["pipeline"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["case"] == "stop")
        .unwrap();
    let s = &mut stop["snapshot"];
    // Both arithmetic identities still hold, with the same retained count.
    s["kernel"]["ring_dropped"] = "1".into();
    s["received"] = "7999".into();
    s["userspace_dropped"] = "3903".into();
    replay_cases::installed(&trial);
}
