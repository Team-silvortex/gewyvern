//! Complete desktop processes and a private profile. No personal settings or provider.
use super::{LEFT, RIGHT, fixtures, pair::PairWindow};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

pub(super) struct Review {
    profile: fixtures::Temp,
    pub(super) left: PathBuf,
    pub(super) right: PathBuf,
    slot: PathBuf,
}

impl Review {
    pub(super) fn new() -> Self {
        let profile = fixtures::Temp::empty();
        let left = profile.0.join("private-first-input.json");
        let right = profile.0.join("private-other-input.json");
        let slot = profile.0.join("timeline-review-v1/progress");
        fs::write(&left, LEFT).unwrap();
        fs::write(&right, RIGHT).unwrap();
        Self {
            profile,
            left,
            right,
            slot,
        }
    }

    pub(super) fn open(&self, reversed: bool) -> PairWindow {
        let mut app = Command::new(std::env::var_os("LESERPENT_AVALONIA_PATH").unwrap());
        app.env_remove("OPENAI_API_KEY")
            .env_remove("LESERPENT_REMOTE_TOKEN")
            .env_remove("LESERPENT_IPC_TOKEN")
            .env_remove("LESERPENT_DAEMON_PATH")
            .env("LESERPENT_VERIFY_REVIEW_DIR", &self.profile.0)
            .arg("--verify-saved-evidence-pair");
        if reversed {
            app.arg(&self.right).arg(&self.left);
        } else {
            app.arg(&self.left).arg(&self.right);
        }
        PairWindow::open(&mut app)
    }

    fn save(&self) -> (PairWindow, Value) {
        // The lock inode survives deletion by design. Reading a fresh or
        // cleared profile must not create directories, keys or another slot.
        let root = self.slot.parent().unwrap();
        let existed = root.exists();
        let mut window = self.open(false);
        window.checkpoint(b'i', "empty");
        let mut initial = window.read_reviewed();
        assert_eq!(initial["lese_harness"]["status"], "verified");
        initial.as_object_mut().unwrap().remove("lese_harness");
        assert_eq!(initial["timeline"]["overlap_ms"], 19);
        assert_eq!(
            root.exists(),
            existed,
            "ordinary reads created the directory"
        );
        assert!(!self.slot.exists() && !self.slot.with_file_name("profile.key").exists());
        window.checkpoint(b's', "saved");
        let payload = fs::read(&self.slot).unwrap();
        assert!(!payload.is_empty() && payload.len() < 65536);
        for path in [&self.slot, &self.slot.with_file_name("profile.key")] {
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        for private in [
            "private-first-input",
            "private-other-input",
            "1801-825000",
            "timeline.recorded",
            "fn main",
        ] {
            assert!(
                !payload
                    .windows(private.len())
                    .any(|b| b == private.as_bytes())
            );
        }
        (window, initial)
    }

    pub(super) fn restore(&self) -> PairWindow {
        // Reversed defaults force the restore action to really bind the saved choices.
        let mut window = self.open(true);
        window.checkpoint(b'i', "available");
        window.checkpoint(b'l', "loaded");
        window
    }
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn reopen_revalidates_the_restored_inputs_before_retaining_any_checks() {
    let review = Review::new();
    let (first, original) = review.save();
    first.close();

    let mut second = review.restore();
    assert_eq!(second.read(), original);
    let interval = json!(["timeline.recorded"]);
    let mut work = json!({
        "schema_version":1, "unchanged_sources":["A","B"], "still_supported":interval,
        "checked_now":[], "pending":[], "no_longer_checkable":[]
    });
    assert_eq!(second.work(), work);
    second.close();

    let mut third = review.restore();
    // Change B *after* restore. The same run ID and duration cannot qualify it.
    let mut other: Value = serde_json::from_str(RIGHT).unwrap();
    other["capture"]["cgroup"] = "/sys/fs/cgroup/reopened-west".into();
    fs::write(&review.right, other.to_string()).unwrap();
    let revised = third.read();
    assert_eq!(revised["timeline"], original["timeline"]);
    assert_ne!(revised["right"], original["right"]);
    work["unchanged_sources"] = json!(["A"]);
    work["still_supported"] = json!([]);
    work["pending"] = interval.clone();
    assert_eq!(third.work(), work);
    work["pending"] = json!([]);
    work["checked_now"] = interval.clone();
    assert_eq!(third.continue_checks(), work);
    third.close();

    fs::remove_file(&review.right).unwrap();
    let mut missing = review.restore();
    assert_eq!(missing.read()["timeline"]["right_gap"], "no_capture");
    work["checked_now"] = json!([]);
    work["pending"] = json!(["timeline.gap_b"]);
    work["no_longer_checkable"] = interval;
    assert_eq!(missing.work(), work);
    missing.close();
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn closing_after_an_edit_keeps_valid_choices_but_not_replaced_selections_or_invalid_input() {
    let review = Review::new();
    let (mut first, _) = review.save();
    let original = fs::read(&review.slot).unwrap();
    first.checkpoint(b'd', "edited");
    assert_eq!(fs::read(&review.slot).unwrap(), original);
    first.close();

    let mut second = review.restore();
    assert_eq!(
        second.continue_restored(),
        json!({
            "schema_version":1, "unchanged_sources":["A","B"],
            "still_supported":["timeline.recorded"],"checked_now":["timeline.gap_a"],
            "pending":[],"no_longer_checkable":[]
        })
    );
    second.checkpoint(b'e', "edited"); // Re-select exactly the same B.
    second.close();

    let mut third = review.restore();
    assert_eq!(
        third.continue_restored(),
        json!({
            "schema_version":1, "unchanged_sources":["A"],
            "still_supported":["timeline.gap_a"],"checked_now":["timeline.recorded"],
            "pending":[],"no_longer_checkable":[]
        })
    );
    let saved = fs::read(&review.slot).unwrap();
    third.checkpoint(b'x', "incomplete");
    third.close();
    assert_eq!(fs::read(&review.slot).unwrap(), saved);
    let mut last = review.restore();
    assert_eq!(last.read()["since_ms"], 1797163200136_u64);
    assert_eq!(
        last.work()["still_supported"],
        json!(["timeline.recorded", "timeline.gap_a"])
    );
    last.close();
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn killed_while_second_reply_is_held_only_keeps_the_confirmed_prefix() {
    let review = Review::new();
    let (mut first, _) = review.save();
    first.checkpoint(b'h', "held");
    drop(first); // Child::kill + wait; there is no close handler or final save.

    let mut next = review.restore();
    let reading = next.read();
    assert_eq!(reading["since_ms"], 1797163200152_u64);
    assert_eq!(reading["timeline"]["left_gap"], "before_cutoff");
    assert_eq!(reading["timeline"]["right_gap"], "before_cutoff");
    let mut work = json!({
        "schema_version":1, "unchanged_sources":["A","B"],
        "still_supported":["timeline.recorded","timeline.gap_a"],
        "checked_now":[], "pending":["timeline.gap_b"], "no_longer_checkable":[]
    });
    assert_eq!(next.work(), work);
    work["checked_now"] = json!(["timeline.gap_b"]);
    work["pending"] = json!([]);
    assert_eq!(next.continue_checks(), work);
    next.close();

    let mut finished = review.restore();
    work["still_supported"] = json!(["timeline.recorded", "timeline.gap_a", "timeline.gap_b"]);
    work["checked_now"] = json!([]);
    assert_eq!(finished.continue_restored(), work);
    finished.checkpoint(b'f', "forgotten");
    assert!(!review.slot.exists());
    assert!(!review.slot.with_file_name("profile.key").exists());
    assert_eq!(finished.work()["pending"], work["still_supported"]);
    finished.close();
    let mut empty = review.open(false);
    empty.checkpoint(b'i', "empty");
    empty.close();
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn close_conflict_keeps_the_edited_window_open_without_overwriting_the_other_window() {
    let review = Review::new();
    let (mut first, _) = review.save();
    let mut second = review.restore();
    second.checkpoint(b'd', "edited");
    first.read();
    first.checkpoint(b'i', "attached");
    first.close();
    let latest = fs::read(&review.slot).unwrap();
    second.checkpoint(b'j', "retained");
    assert_eq!(second.read()["since_ms"], 1797163200136_u64);
    second.close();
    assert_eq!(fs::read(&review.slot).unwrap(), latest);
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn stale_writers_cannot_replace_or_resurrect_progress_and_invalid_state_is_optional() {
    let review = Review::new();
    let (mut current, original) = review.save();
    let mut stale = review.restore();
    let mut old_reader = review.open(false);
    assert_eq!(current.read(), original);
    current.checkpoint(b'i', "attached");
    let newest = fs::read(&review.slot).unwrap();
    old_reader.checkpoint(b'l', "changed");
    old_reader.close();
    assert_eq!(stale.read(), original);
    stale.checkpoint(b'i', "changed");
    assert_eq!(fs::read(&review.slot).unwrap(), newest);
    stale.close();

    let mut other = review.restore();
    current.checkpoint(b'f', "forgotten");
    current.close();
    assert_eq!(other.read(), original);
    other.checkpoint(b'i', "changed");
    other.close();
    assert!(!review.slot.exists());

    let (fresh, _) = review.save();
    fresh.close();
    let mut corrupted = fs::read(&review.slot).unwrap();
    *corrupted.last_mut().unwrap() ^= 1;
    fs::write(&review.slot, &corrupted).unwrap();
    let mut invalid = review.open(false);
    invalid.checkpoint(b'l', "invalid");
    assert_eq!(invalid.read(), original);
    assert_eq!(fs::read(&review.slot).unwrap(), corrupted);
    invalid.checkpoint(b'f', "forgotten");
    invalid.close();
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn leftover_writes_missing_keys_and_large_or_linked_files_do_not_become_answers() {
    let review = Review::new();
    let (first, expected) = review.save();
    first.close();
    let pending = review.slot.with_file_name("pending");
    let key = review.slot.with_file_name("profile.key");

    // A killed writer left a partial staging file, not a newer checkpoint.
    fs::copy(&review.slot, &pending).unwrap();
    fs::write(&pending, b"partial").unwrap();
    let mut current = review.restore();
    assert_eq!(fs::read(&pending).unwrap(), b"partial");
    assert_eq!(current.read(), expected);
    current.close();
    assert!(!pending.exists());

    fs::remove_file(&key).unwrap();
    let mut missing = review.open(false);
    missing.checkpoint(b'l', "invalid");
    assert_eq!(missing.read(), expected);
    assert_eq!(missing.work()["pending"], json!(["timeline.recorded"]));
    assert!(!key.exists());
    missing.checkpoint(b'f', "forgotten");
    missing.close();

    let (next, _) = review.save();
    next.close();
    fs::write(&review.slot, vec![0; 65537]).unwrap();
    let mut large = review.open(false);
    large.checkpoint(b'l', "invalid");
    assert_eq!(large.read(), expected);
    large.checkpoint(b'f', "forgotten");
    large.close();
    assert!(!review.slot.exists() && !key.exists());

    std::os::unix::fs::symlink(&review.right, &review.slot).unwrap();
    let mut linked = review.open(false);
    linked.checkpoint(b'i', "unavailable");
    assert_eq!(linked.read(), expected);
    linked.close();
    assert_eq!(fs::read_to_string(&review.right).unwrap(), RIGHT);
    assert!(review.slot.is_symlink() && !key.exists());
}
