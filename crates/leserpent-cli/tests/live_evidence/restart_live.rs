use super::{Case, LEFT, RIGHT, TLS, Target, fixtures, process, remote_pair_with_review};
use serde_json::{Value, json};

#[test]
#[ignore = "requires built leserpentd, sibling leserpent-lese and an Avalonia desktop session"]
fn live_review_restart_rebinds_reordered_sources_and_rejects_a_same_name_replacement() {
    let daemon = std::env::var_os("LESERPENTD_PATH").expect("set LESERPENTD_PATH");
    let review_dir = fixtures::Temp::empty();
    let a = Target::authenticated(LEFT, Case::Stable);
    let b = Target::authenticated(RIGHT, Case::Stable);
    let east = fixtures::Temp::new();
    let west = fixtures::Temp::new();
    let peer = "test-issuer-peer-222222222222222222222222";
    let first = process::free_address();
    let _east = process::start(&daemon, &east, TLS, &[("dns", &a)], first);
    let second = process::free_address();
    let _west = process::start(&daemon, &west, peer, &[("dns", &b)], second);
    let (e, w) = ((&east, first, TLS), (&west, second, peer));
    let open = |x, y| remote_pair_with_review(&daemon, x, y, "dns@1", &review_dir.0).1;

    let mut initial = open(e, w);
    initial.checkpoint(b'i', "empty");
    assert_eq!((a.count(), b.count()), (0, 0));
    let mut expected = initial.read_reviewed();
    assert_eq!((a.count(), b.count()), (5, 5));
    assert_eq!(expected["lese_harness"]["status"], "verified");
    expected.as_object_mut().unwrap().remove("lese_harness");
    assert_eq!(expected["assessment"], "overlapping_facts");
    assert_eq!(expected["timeline"]["overlap_ms"], 19);
    assert_eq!(expected["timeline"]["aligned"], "unknown_clock");
    assert!(expected["timeline"]["clock_b_minus_a_ms"].is_null());
    assert_ne!(
        expected["left"]["authority"],
        expected["right"]["authority"]
    );
    for (side, sample) in [("left", LEFT), ("right", RIGHT)] {
        let sample: Value = serde_json::from_str(sample).unwrap();
        let source = &expected[side];
        assert!(!source["authority"].as_str().unwrap().is_empty());
        assert_eq!(source["runtime"], "dns");
        assert_eq!(source["session"], "observed");
        assert_eq!(source["binding"]["expected_revision"], "1");
        assert_eq!(source["binding"]["generation"], "a".repeat(32));
        assert_eq!(
            source["capture"]["facts"]["first_ms"],
            sample["facts"][0]["ts_ms"]
        );
    }
    let recorded = json!(["timeline.recorded"]);
    let mut work = json!({
        "schema_version":1, "unchanged_sources":[], "still_supported":[],
        "checked_now":recorded, "pending":[], "no_longer_checkable":[]
    });
    assert_eq!(initial.work(), work);
    initial.checkpoint(b's', "saved");
    initial.checkpoint(b'i', "attached");
    initial.close();
    assert_eq!((a.count(), b.count()), (5, 5));

    // Loading only resolves the selectors. A fresh read must recover A/B, not
    // the new window's B/A defaults, without replaying the verified visit.
    let mut reversed = open(w, e);
    reversed.checkpoint(b'i', "available");
    reversed.checkpoint(b'l', "loaded");
    reversed.checkpoint(b'i', "attached");
    assert_eq!((a.count(), b.count()), (5, 5));
    assert_eq!(reversed.read(), expected);
    assert_eq!((a.count(), b.count()), (10, 10));
    work["unchanged_sources"] = json!(["A", "B"]);
    work["still_supported"] = recorded.clone();
    work["checked_now"] = json!([]);
    assert_eq!(reversed.work(), work);
    reversed.close();
    assert_eq!((a.count(), b.count()), (10, 10));

    // C duplicates B's dns@1 and publication. Missing B must not even move
    // the available A from the right selector to the left.
    let c = Target::authenticated(RIGHT, Case::Stable);
    let other = fixtures::Temp::new();
    let token = "test-issuer-other-333333333333333333333333";
    let third = process::free_address();
    let _other = process::start(&daemon, &other, token, &[("dns", &c)], third);
    let counts = || (a.count(), b.count(), c.count());
    let mut replacement = open((&other, third, token), e);
    replacement.checkpoint(b'i', "available");
    replacement.checkpoint(b'l', "session");
    replacement.checkpoint(b'i', "available");
    assert_eq!(counts(), (10, 10, 0));
    let current = replacement.read();
    assert_eq!(counts(), (15, 10, 5));
    assert_eq!(current["right"], expected["left"]);
    assert_ne!(current["left"]["authority"], expected["right"]["authority"]);
    assert_eq!(current["left"]["capture"], expected["right"]["capture"]);
    assert_eq!(current["left"]["binding"], expected["right"]["binding"]);
    work["unchanged_sources"] = json!([]);
    work["still_supported"] = json!([]);
    work["pending"] = recorded.clone();
    assert_eq!(replacement.work(), work);

    // Only the unattached window sees the transition. The saved A/B interval
    // stays identical, but its old generation can no longer support the row.
    a.change_on_next_read("b".repeat(32));
    let gap = replacement.read();
    assert_eq!(counts(), (20, 10, 10));
    assert_eq!(gap["left"], current["left"]);
    assert_eq!(gap["right"]["session"], "generation_mismatch");
    assert!(gap["right"]["capture"].is_null() && gap["right"]["binding"].is_null());
    replacement.close();
    assert_eq!(counts(), (20, 10, 10));

    let mut resumed = open(w, e);
    resumed.checkpoint(b'i', "available");
    resumed.checkpoint(b'l', "loaded");
    assert_eq!(counts(), (20, 10, 10));
    expected["left"]["binding"]["generation"] = json!("b".repeat(32));
    assert_eq!(resumed.read(), expected);
    assert_eq!(counts(), (25, 15, 10));
    work["unchanged_sources"] = json!(["B"]);
    assert_eq!(resumed.work(), work);
    work["pending"] = json!([]);
    work["checked_now"] = recorded;
    assert_eq!(resumed.continue_checks(), work);
    assert_eq!(counts(), (25, 15, 10));
    resumed.checkpoint(b'f', "forgotten");
    resumed.checkpoint(b'i', "empty");
    resumed.close();
    assert_eq!(counts(), (25, 15, 10));
}
