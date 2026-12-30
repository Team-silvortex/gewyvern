//! One Hub process per case, with private saved inputs and no live sessions.
use super::{LEFT, RIGHT, invoke, pair::PairWindow, publication, restart::Review};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

const CUTOFF: &str = "1797163200136";
const UNCONFIRMED_GAP: &str = "why:recorded=span,gap_a=unconfirmed;cutoff=A:1";

struct SavedPair {
    window: PairWindow,
    cli: Command,
    review: Review,
}

impl SavedPair {
    fn open() -> Self {
        let review = Review::new();
        let cli = publication::compare(
            Path::new(env!("CARGO_BIN_EXE_leserpent")),
            &review.left,
            &review.right,
        );
        Self {
            window: review.open(false),
            cli,
            review,
        }
    }

    fn take_over(&mut self, expected: Value) {
        assert_eq!(self.window.work(), expected);
        // The probe releases the held receipt after the click and waits for
        // it to drain. It must not have committed, even on an unchanged view.
        self.window.checkpoint(b't', "taken");
        assert_eq!(self.window.work(), expected);
    }

    fn hand_back(&mut self, expected: Value) {
        // Check before any explicit read could repair a stale comparison.
        assert_eq!(self.window.hand_back(), expected);
        assert_eq!(self.window.work(), expected);
    }

    fn take_over_interval(&mut self) {
        assert_eq!(self.window.read(), invoke(&mut self.cli, 0));
        self.take_over(json!({
            "schema_version":1, "unchanged_sources":[], "still_supported":[],
            "checked_now":[], "pending":["timeline.recorded"], "no_longer_checkable":[]
        }));
    }

    fn take_over_gap(&mut self) -> Value {
        let initial = self.window.read_reviewed();
        assert_eq!(initial["lese_harness"]["status"], "verified");
        assert_eq!(initial["timeline"]["overlap_ms"], 19);
        self.window.checkpoint(b's', "saved");
        self.window.checkpoint(b'd', "edited");
        self.cli.args(["--since-ms", CUTOFF]);
        let report = self.window.read();
        assert_eq!(report, invoke(&mut self.cli, 3));
        assert_eq!(report["timeline"]["left_gap"], "before_cutoff");
        self.take_over(json!({
            "schema_version":1, "unchanged_sources":["A","B"],
            "still_supported":["timeline.recorded"], "checked_now":[],
            "pending":["timeline.gap_a"], "no_longer_checkable":[]
        }));
        report
    }
}

#[test]
#[ignore = "requires an Avalonia desktop and local leserpentd/leserpent-lese executables"]
fn editing_the_cutoff_during_takeover_adds_a_gap_to_the_unconfirmed_interval() {
    let mut pair = SavedPair::open();
    pair.take_over_interval();
    pair.window.checkpoint(b'y', "why:");
    pair.window.checkpoint(b'g', "edited");
    pair.hand_back(json!({
        "schema_version":1, "unchanged_sources":["A","B"], "still_supported":[],
        "checked_now":["timeline.recorded","timeline.gap_a"], "pending":[], "no_longer_checkable":[]
    }));
    pair.window
        .checkpoint(b'y', "why:recorded=unconfirmed,gap_a=new;cutoff=A:1");

    let current = pair.window.read();
    assert_eq!(current, invoke(pair.cli.args(["--since-ms", CUTOFF]), 3));
    assert_eq!(current["timeline"]["overlap_ms"], 19);
    assert_eq!(current["timeline"]["left_gap"], "before_cutoff");
    assert!(current["timeline"]["right_gap"].is_null());
    assert_eq!(
        pair.window.work(),
        json!({
            "schema_version":1, "unchanged_sources":["A","B"],
            "still_supported":["timeline.recorded","timeline.gap_a"],
            "checked_now":[], "pending":[], "no_longer_checkable":[]
        })
    );
    pair.window.checkpoint(b'i', "empty");
    pair.window.close();
}

#[test]
#[ignore = "requires an Avalonia desktop and local leserpentd/leserpent-lese executables"]
fn unchanged_hand_back_keeps_the_confirmed_interval_and_checks_only_the_gap() {
    let mut pair = SavedPair::open();
    let previous = pair.take_over_gap();
    pair.window
        .checkpoint(b'y', "why:recorded=span,gap_a=new;cutoff=A:1");
    pair.hand_back(json!({
        "schema_version":1, "unchanged_sources":["A","B"],
        "still_supported":["timeline.recorded"], "checked_now":["timeline.gap_a"],
        "pending":[], "no_longer_checkable":[]
    }));
    pair.window.checkpoint(b'y', UNCONFIRMED_GAP);
    assert_eq!(pair.window.read(), previous);
    pair.window
        .checkpoint(b'y', "why:recorded=span,gap_a=gap;cutoff=A:1");
    pair.window.close();
}

#[test]
#[ignore = "requires an Avalonia desktop and local leserpentd/leserpent-lese executables"]
fn closing_during_takeover_never_saves_a_late_receipt_or_auto_continues() {
    let mut pair = SavedPair::open();
    let previous = pair.take_over_gap();
    pair.window.close();
    let mut reopened = pair.review.restore();
    assert_eq!(reopened.read(), previous);
    let mut work = json!({
        "schema_version":1, "unchanged_sources":["A","B"], "still_supported":["timeline.recorded"],
        "checked_now":[], "pending":["timeline.gap_a"], "no_longer_checkable":[]
    });
    assert_eq!(reopened.work(), work);
    reopened.checkpoint(b'y', UNCONFIRMED_GAP);
    work["checked_now"] = work["pending"].take();
    work["pending"] = json!([]);
    assert_eq!(reopened.continue_checks(), work);
    reopened.checkpoint(b'y', UNCONFIRMED_GAP);
    reopened.close();
}

#[test]
#[ignore = "requires an Avalonia desktop and local leserpentd/leserpent-lese executables"]
fn replacing_b_during_takeover_rechecks_the_identical_interval_without_a_ui_edit() {
    let mut pair = SavedPair::open();
    let previous = pair.take_over_gap();
    let mut replacement: Value = serde_json::from_str(RIGHT).unwrap();
    replacement["capture"]["cgroup"] = "/sys/fs/cgroup/takeover-west".into();
    fs::write(&pair.review.right, replacement.to_string()).unwrap();

    pair.hand_back(json!({
        "schema_version":1, "unchanged_sources":["A"], "still_supported":[],
        "checked_now":["timeline.recorded","timeline.gap_a"], "pending":[], "no_longer_checkable":[]
    }));
    pair.window
        .checkpoint(b'y', "why:recorded=changed:B,gap_a=unconfirmed;cutoff=A:1");
    let current = pair.window.read();
    assert_eq!(current, invoke(&mut pair.cli, 3));
    assert_eq!(current["left"], previous["left"]);
    assert_eq!(current["timeline"], previous["timeline"]);
    let before = &previous["right"]["capture"];
    let after = &current["right"]["capture"];
    assert_eq!(after["run_id"], before["run_id"]);
    assert_ne!(after["scope_sha256"], before["scope_sha256"]);
    pair.window.close();
}

#[test]
#[ignore = "requires an Avalonia desktop and local leserpentd/leserpent-lese executables"]
fn losing_a_during_takeover_retires_the_interval_even_if_the_file_returns() {
    let mut pair = SavedPair::open();
    pair.take_over_interval();
    fs::remove_file(&pair.review.left).unwrap();
    pair.hand_back(json!({
        "schema_version":1, "unchanged_sources":["B"], "still_supported":[],
        "checked_now":["timeline.gap_a"], "pending":[], "no_longer_checkable":["timeline.recorded"]
    }));
    pair.window
        .checkpoint(b'y', "why:gap_a=new,recorded=removed");
    let missing = pair.window.read();
    assert_eq!(missing, invoke(&mut pair.cli, 3));
    assert_eq!(missing["timeline"]["left_gap"], "no_capture");
    pair.window.checkpoint(b'y', "why:gap_a=unmatched:A");

    fs::write(&pair.review.left, LEFT).unwrap();
    assert_eq!(pair.window.read(), invoke(&mut pair.cli, 0));
    let mut work = json!({
        "schema_version":1, "unchanged_sources":["B"], "still_supported":[],
        "checked_now":[], "pending":["timeline.recorded"], "no_longer_checkable":["timeline.gap_a"]
    });
    assert_eq!(pair.window.work(), work);
    pair.window
        .checkpoint(b'y', "why:recorded=new,gap_a=removed");
    work["checked_now"] = work["pending"].take();
    work["pending"] = json!([]);
    assert_eq!(pair.window.continue_checks(), work);
    pair.window.close();
}
