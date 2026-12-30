//! Audit the redacted live trial. The protocol tests replay the actual time bands.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn record() -> Value {
    serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_independent_pair_20261230.json"
    ))
    .unwrap()
}

fn case<'a>(record: &'a Value, name: &str) -> &'a Value {
    record["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["case"] == name)
        .unwrap_or_else(|| panic!("missing live pair: {name}"))
}

#[test]
fn two_daemon_environments_reconcile_guest_counters_without_claiming_physical_hosts() {
    let r = record();
    let installed: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/gewyvern_publication_installed_20261230.json"
    ))
    .unwrap();
    let deb = installed["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["format"] == "deb")
        .unwrap();
    for field in ["commit", "ci_run", "artifact_id"] {
        assert_eq!(r["build"][field], installed["source"][field]);
    }
    assert_eq!(r["build"]["deb_sha256"], deb["package_sha256"]);
    assert_eq!(r["build"]["collector_sha256"], deb["product"]["cli_sha256"]);
    let scope = &r["scope"];
    assert_eq!(scope["independent_daemon_environments"], true);
    assert_eq!(scope["guest_production_collectors"], true);
    for field in [
        "cloud_physical_host_attested",
        "host_kernel_bpf",
        "independent_host_gate_passed",
    ] {
        assert_eq!(scope[field], false);
    }
    assert_eq!(scope["sources"]["U"]["accelerator"], "KVM");
    assert_eq!(scope["sources"]["C"]["accelerator"], "TCG");
    let mut runs = BTreeMap::new();
    let mut totals = (0, 0, 0);
    for terminal in r["runs"].as_array().unwrap() {
        let run = terminal["run"].as_str().unwrap();
        let matched = terminal["matched"].as_u64().unwrap();
        let kept = terminal["retained"].as_u64().unwrap();
        let lost = terminal["userspace_dropped"].as_u64().unwrap();
        assert_eq!(matched, 4 * terminal["exchanges"].as_u64().unwrap());
        assert_eq!(matched, kept + lost);
        assert_eq!(terminal["final_accounted"], true);
        assert_eq!(terminal["incomplete"], lost != 0);
        assert_eq!(terminal["exit"], if lost == 0 { 0 } else { 3 });
        assert!(runs.insert(run, terminal).is_none());
        totals = (totals.0 + matched, totals.1 + kept, totals.2 + lost);
    }
    assert_eq!((runs.len(), totals), (12, (408, 392, 16)));
    let mut publications = BTreeMap::new();
    for sample in r["cases"].as_array().unwrap() {
        assert_ne!(sample["a"]["source"], sample["b"]["source"]);
        for side in [&sample["a"], &sample["b"]] {
            if side["session"] != "observed" {
                for field in ["run", "authority", "generation", "window", "span_ms"] {
                    assert!(side.get(field).is_none());
                }
                continue;
            }
            let run = side["run"].as_str().unwrap();
            let source = side["source"].as_str().unwrap();
            assert!(run.starts_with(source));
            assert!(
                side["authority"]
                    .as_str()
                    .unwrap()
                    .starts_with(&format!("daemon-{source}"))
            );
            let generation = side["generation"].as_u64().unwrap();
            if let Some(previous) = publications.insert(generation, side) {
                assert_eq!(previous, side, "changed publication {generation}");
            }
            for counter in ["matched", "retained", "userspace_dropped"] {
                assert!(side[counter].as_u64().unwrap() <= runs[run][counter].as_u64().unwrap());
            }
        }
    }
}

#[test]
fn changing_publications_are_not_counted_as_same_generation_pairs() {
    let r = record();
    let pairs = r["cases"].as_array().unwrap();
    let outside = r["outside"].as_array().unwrap();
    let summary = &r["summary"];
    let mut reads = BTreeSet::new();
    let mut sessions = BTreeMap::new();
    let mut generations = BTreeSet::new();
    let mut observe = |status: &Value, generation: &Value, count| {
        let key = status.as_str().unwrap();
        *sessions.entry(key.to_owned()).or_insert(0u64) += count;
        assert_eq!(generation.is_number(), key == "observed");
        if let Some(id) = generation.as_u64() {
            generations.insert(id);
        }
    };
    for pair in pairs {
        for side in [&pair["a"], &pair["b"]] {
            observe(&side["session"], &side["generation"], 2);
        }
    }
    for cross in outside {
        let bracket = cross["bracket"].as_array().unwrap();
        assert_ne!(bracket[0], bracket[1]);
        for (i, reader) in ["cli", "hub"].iter().enumerate() {
            let seen = &cross["seen"][i];
            assert!(seen.is_null() || bracket.contains(seen));
            observe(&cross[*reader], seen, 1);
        }
        observe(&cross["peer"], &cross["peer_generation"], 2);
    }
    let mut reviews = 0;
    for pair in pairs.iter().chain(outside) {
        assert!(reads.insert(pair["read"].as_u64().unwrap()));
        reviews += usize::from(pair["action"] == "review");
    }
    assert_eq!((pairs.len(), outside.len(), reviews), (35, 18, 25));
    assert_eq!(summary["paired_reads"], reads.len());
    assert_eq!(summary["comparable"], pairs.len());
    assert_eq!(summary["raw_timeline_agreements"], pairs.len());
    assert_eq!(summary["reference_changed"], outside.len());
    assert_eq!(summary["harness_reads"], reviews);
    assert_eq!(summary["distinct_observed_generations"], generations.len());
    assert_eq!(summary["matched_observations"], sessions["observed"]);
    assert_eq!(summary["side_results"], serde_json::json!(sessions));
    assert_eq!(pairs.iter().filter(|p| p["cli"].is_object()).count(), 12);
    let fast = r["disruptions"]["fast_cloud_reads"].as_array().unwrap();
    assert_eq!(fast.len(), 5);
    for read in fast {
        if let Some(pair) = pairs.iter().find(|p| p["read"] == *read) {
            assert_eq!(pair["b"]["session"], "generation_mismatch");
        } else {
            let cross = outside.iter().find(|p| p["read"] == *read).unwrap();
            assert_eq!(cross["changed"], "U");
            assert_eq!(cross["peer"], "generation_mismatch");
        }
    }
    let same = pairs
        .iter()
        .filter(|p| p["cli"]["aligned"] == p["hub"]["aligned"])
        .count();
    assert_eq!(summary["aligned_label_agreements"], same);
    assert_eq!(same, 34);
}

#[test]
fn identity_follows_the_daemon_and_collector_not_the_screen_position() {
    let r = record();
    let forward = case(&r, "same-generations-forward");
    let reverse = case(&r, "same-generations-reverse");
    assert_eq!(forward["a"], reverse["b"]);
    assert_eq!(forward["b"], reverse["a"]);
    assert_eq!(reverse["reported"], "a_before_b");
    assert_eq!(reverse["cli"]["aligned"], "overlap");
    assert_eq!(reverse["hub"]["aligned"], "ambiguous");
    let before = case(&r, "before-lease");
    let during = case(&r, "during-lease");
    let after = case(&r, "after-lease");
    assert_eq!(before["hub_window"], during["hub_window"]);
    assert_eq!(during["hub_window"], after["hub_window"]);
    assert_eq!(during["b"]["session"], "unavailable");
    assert_eq!(during["a"], after["a"]);
    assert_ne!(before["b"]["authority"], after["b"]["authority"]);
    assert_eq!(before["b"]["run"], after["b"]["run"]);
    let direct = &r["disruptions"]["cloud_reference_while_daemon_down"];
    assert_eq!(direct["read"], during["read"]);
    for field in [
        "generation",
        "run",
        "matched",
        "retained",
        "window",
        "span_ms",
    ] {
        assert_eq!(after["b"][field], direct[field]);
    }
    let hit = &case(&r, "limit-hit")["b"];
    let next = &case(&r, "limit-next-nonempty")["b"];
    let fresh = &case(&r, "fresh-run")["b"];
    assert_eq!(hit["run"], next["run"]);
    assert_eq!(hit["userspace_dropped"], 16);
    assert_eq!(next["userspace_dropped"], 16);
    assert_eq!(next["retained"], 8);
    assert_eq!(fresh["authority"], next["authority"]);
    assert_ne!(fresh["run"], next["run"]);
    assert_eq!(fresh["userspace_dropped"], 0);
}
