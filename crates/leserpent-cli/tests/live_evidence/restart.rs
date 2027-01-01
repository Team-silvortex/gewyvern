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
        self.open_with(None, reversed)
    }

    fn open_with(&self, seed: Option<&std::ffi::OsStr>, reversed: bool) -> PairWindow {
        let current = std::env::var_os("LESERPENT_AVALONIA_PATH").unwrap();
        // AppKit expects the physical bundle path, even for a build under /var/folders.
        let desktop = PathBuf::from(seed.unwrap_or(&current));
        let desktop = if seed.is_some() || desktop.is_absolute() {
            desktop.canonicalize().expect("resolve desktop test build")
        } else {
            desktop
        };
        let mut app = Command::new(&desktop);
        if seed.is_some() {
            assert_ne!(
                desktop,
                PathBuf::from(current)
                    .canonicalize()
                    .expect("resolve current desktop"),
                "the previous desktop must be a separate build"
            );
            // The previous bundle must read and save with its own helpers.
            app.env_remove("LESERPENTD_PATH");
        }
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
fn hand_back_after_reopen_retains_only_unchanged_evidence() {
    // The previous build may seed a profile but must never handle a restored visit.
    let previous = std::env::var_os("LESERPENT_PREVIOUS_AVALONIA_PATH");
    eprintln!("separate desktop seed supplied: {}", previous.is_some());
    for replace in [false, true] {
        let review = Review::new();
        let mut seed = review.open_with(previous.as_deref(), false);
        seed.checkpoint(b'i', "empty");
        let before = seed.read_reviewed();
        assert_eq!(before["lese_harness"]["status"], "verified");
        assert_eq!(before["timeline"]["overlap_ms"], 19);
        seed.checkpoint(b's', "saved");
        seed.checkpoint(b'd', "edited");
        seed.close();

        let mut resumed = review.restore();
        let current = resumed.read();
        assert_eq!(current["since_ms"], 1797163200136_u64);
        let mut work = json!({
            "schema_version":1, "unchanged_sources":["A","B"],
            "still_supported":["timeline.recorded"], "checked_now":[],
            "pending":["timeline.gap_a"], "no_longer_checkable":[]
        });
        assert_eq!(resumed.work(), work);
        resumed.checkpoint(b't', "taken");
        assert_eq!(resumed.work(), work);
        if replace {
            let mut changed: Value = serde_json::from_str(RIGHT).unwrap();
            changed["capture"]["cgroup"] = "/sys/fs/cgroup/replaced-west".into();
            fs::write(&review.right, changed.to_string()).unwrap();
            work["unchanged_sources"] = json!(["A"]);
            work["still_supported"] = json!([]);
            work["checked_now"] = json!(["timeline.recorded", "timeline.gap_a"]);
        } else {
            work["checked_now"] = json!(["timeline.gap_a"]);
        }
        work["pending"] = json!([]);
        assert_eq!(resumed.hand_back(), work);
        resumed.close();

        let mut last = review.restore();
        let reopened = last.read();
        assert_eq!(reopened["timeline"], current["timeline"]);
        assert_eq!(reopened["right"] != current["right"], replace);
        assert_eq!(
            last.work(),
            json!({
                "schema_version":1, "unchanged_sources":["A","B"],
                "still_supported":["timeline.recorded","timeline.gap_a"],
                "checked_now":[], "pending":[], "no_longer_checkable":[]
            })
        );
        last.close();
    }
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
    verify_and_resume_confirmed_prefix(&review);
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn closing_a_stale_restored_draft_cannot_replace_a_killed_window_confirmed_prefix() {
    let review = Review::new();
    let (seed, _) = review.save();
    seed.close();
    let mut stale = review.restore();
    let mut writer = review.restore();
    stale.checkpoint(b'd', "edited");

    // Restore alone supplies no receipt. Recheck the interval before holding gap B.
    assert_eq!(writer.read_reviewed()["lese_harness"]["status"], "verified");
    writer.checkpoint(b'h', "held");
    let prefix = fs::read(&review.slot).unwrap();
    drop(writer);

    stale.checkpoint(b'j', "retained");
    assert_eq!(fs::read(&review.slot).unwrap(), prefix);
    stale.close();
    assert_eq!(fs::read(&review.slot).unwrap(), prefix);
    verify_and_resume_confirmed_prefix(&review);
}

fn verify_and_resume_confirmed_prefix(review: &Review) {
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
fn application_quit_waits_for_the_last_edit_then_completes() {
    let review = Review::new();
    let (seed, _) = review.save();
    seed.close();
    let mut window = review.restore();
    window.checkpoint(b'd', "edited");
    window.quit(false);
    let mut reopened = review.restore();
    assert_eq!(reopened.read()["since_ms"], 1797163200136_u64);
    assert_eq!(reopened.work()["pending"], json!(["timeline.gap_a"]));
    reopened.close();
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn application_quit_is_vetoed_if_one_of_two_edited_windows_loses_the_save() {
    let review = Review::new();
    let (seed, _) = review.save();
    seed.close();
    let mut window = review.restore();
    window.checkpoint(b'd', "edited");
    window.quit(true);
    let mut reopened = review.restore();
    assert_eq!(reopened.read()["since_ms"], 1797163200152_u64);
    assert_eq!(
        reopened.work()["pending"],
        json!(["timeline.gap_a", "timeline.gap_b"])
    );
    reopened.close();
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn killing_a_staged_autosave_with_a_competing_draft_restores_the_seed() {
    interrupt_contended_autosave(SavePoint::Staged);
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn killing_a_published_autosave_with_a_competing_draft_restores_both_pending_gaps() {
    interrupt_contended_autosave(SavePoint::Published);
}

enum SavePoint {
    Staged,
    Published,
}

fn interrupt_contended_autosave(point: SavePoint) {
    let review = Review::new();
    let (seed, original) = review.save();
    seed.close();
    let pending = review.slot.with_file_name("pending");
    let saved = fs::read(&review.slot).unwrap();
    let mut contender = review.restore();
    let mut owner = review.restore();
    contender.checkpoint(b'd', "edited");
    assert_eq!(fs::read(&review.slot).unwrap(), saved);
    assert!(!pending.try_exists().unwrap());

    // Both barriers hold writer.lock. Only the rename commits the new cutoff.
    match point {
        SavePoint::Staged => owner.checkpoint(b'k', "staged"),
        SavePoint::Published => owner.checkpoint(b'm', "published"),
    }
    let committed = fs::read(&review.slot).unwrap();
    let staged = match point {
        SavePoint::Staged => {
            assert_eq!(committed, saved);
            let bytes = fs::read(&pending).unwrap();
            assert!(!bytes.is_empty() && bytes != saved);
            Some(bytes)
        }
        SavePoint::Published => {
            assert!(!committed.is_empty() && committed != saved);
            None
        }
    };
    let assert_unchanged = || {
        assert_eq!(fs::read(&review.slot).unwrap(), committed);
        match &staged {
            Some(bytes) => assert_eq!(fs::read(&pending).unwrap(), *bytes),
            None => assert!(!pending.try_exists().unwrap()),
        }
    };
    assert_unchanged();

    let mut work = json!({
        "schema_version":1, "unchanged_sources":["A","B"],
        "still_supported":["timeline.recorded"], "checked_now":[],
        "pending":["timeline.gap_a"], "no_longer_checkable":[]
    });
    let draft = contender.read();
    assert_eq!(draft["since_ms"], 1797163200136_u64);
    contender.checkpoint(b'i', "unavailable");
    assert_eq!(contender.work(), work);
    assert_unchanged();
    owner.kill_and_wait();
    assert_unchanged();

    // Even when the seed is still current, losing the lock detached this draft.
    assert_eq!(contender.read(), draft);
    contender.checkpoint(b'i', "unavailable");
    assert_unchanged();

    // Restore is read-only. The next comparison is the first new writer.
    let mut next = review.restore();
    assert_unchanged();
    let reading = next.read();
    next.checkpoint(b'i', "attached");
    assert!(!pending.try_exists().unwrap());
    assert_ne!(fs::read(&review.slot).unwrap(), committed);
    match point {
        SavePoint::Staged => {
            assert!(reading["since_ms"].is_null());
            assert_eq!(reading, original);
            work["pending"] = json!([]);
        }
        SavePoint::Published => {
            assert_eq!(reading["since_ms"], 1797163200152_u64);
            assert_eq!(reading["timeline"]["left_gap"], "before_cutoff");
            assert_eq!(reading["timeline"]["right_gap"], "before_cutoff");
            work["pending"] = json!(["timeline.gap_a", "timeline.gap_b"]);
        }
    }
    assert_eq!(next.work(), work);
    if matches!(point, SavePoint::Published) {
        work["checked_now"] = work["pending"].take();
        work["pending"] = json!([]);
        assert_eq!(next.continue_checks(), work);
        next.checkpoint(b'i', "attached");
        work["still_supported"] = json!(["timeline.recorded", "timeline.gap_a", "timeline.gap_b"]);
        work["checked_now"] = json!([]);
    }
    next.close();
    let completed = fs::read(&review.slot).unwrap();
    contender.checkpoint(b'i', "unavailable");
    contender.checkpoint(b'J', "retained");
    contender.close();
    assert_eq!(fs::read(&review.slot).unwrap(), completed);
    assert!(!pending.try_exists().unwrap());

    let mut reopened = review.restore();
    assert_eq!(reopened.read(), reading);
    assert_eq!(reopened.work(), work);
    reopened.close();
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
fn competing_first_saves_recover_only_the_acknowledged_windows_checks() {
    for verified_first in [true, false] {
        let review = Review::new();
        let mut verified = review.open(false);
        let mut pending = review.open(false);
        let mut result = verified.read_reviewed();
        assert_eq!(result["lese_harness"]["status"], "verified");
        result.as_object_mut().unwrap().remove("lese_harness");
        assert_eq!(pending.read(), result);
        let row = json!(["timeline.recorded"]);
        assert_eq!(verified.work()["checked_now"], row);
        assert_eq!(pending.work()["pending"], row);
        assert!(!review.slot.parent().unwrap().exists());

        let (first, second) = if verified_first {
            verified.remember_both(&mut pending)
        } else {
            pending.remember_both(&mut verified)
        };
        let (won_verified, rejected) = match (first.as_str(), second.as_str()) {
            ("saved", refused @ ("changed" | "unavailable")) => (verified_first, refused),
            (refused @ ("changed" | "unavailable"), "saved") => (!verified_first, refused),
            other => panic!("expected exactly one first save: {other:?}"),
        };
        let (winner, mut loser) = if won_verified {
            (verified, pending)
        } else {
            (pending, verified)
        };
        let committed = fs::read(&review.slot).unwrap();
        winner.kill_and_wait();
        loser.checkpoint(b'i', rejected);
        loser.close();
        assert_eq!(fs::read(&review.slot).unwrap(), committed);
        let mut reopened = review.restore();
        assert_eq!(reopened.read(), result);
        let work = reopened.work();
        assert_eq!(work["checked_now"], json!([]));
        let (kept, outstanding) = if won_verified {
            (row, json!([]))
        } else {
            (json!([]), row)
        };
        assert_eq!(work["still_supported"], kept);
        assert_eq!(work["pending"], outstanding);
        reopened.close();
    }
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn remember_from_a_stale_empty_window_cannot_revive_forgotten_progress() {
    let review = Review::new();
    let key = review.slot.with_file_name("profile.key");
    let checked = json!({
        "schema_version":1, "unchanged_sources":[], "still_supported":[],
        "checked_now":["timeline.recorded"], "pending":[], "no_longer_checkable":[]
    });

    // The second empty observation follows a Forget; directory existence alone
    // cannot distinguish it from the next empty observation.
    for _ in 0..2 {
        let mut stale = review.open(false);
        stale.checkpoint(b'i', "empty");
        assert_eq!(stale.read_reviewed()["lese_harness"]["status"], "verified");
        assert_eq!(stale.work(), checked);

        let (mut writer, _) = review.save();
        writer.checkpoint(b'f', "forgotten");
        writer.close();
        assert!(!review.slot.exists() && !key.exists());

        stale.checkpoint(b's', "changed");
        assert!(!review.slot.exists() && !key.exists());
        assert_eq!(stale.work(), checked);
        stale.close();
        assert!(!review.slot.exists() && !key.exists());
    }

    let (fresh, expected) = review.save();
    fresh.close();
    let mut reopened = review.restore();
    assert_eq!(reopened.read(), expected);
    assert_eq!(reopened.work()["still_supported"], checked["checked_now"]);
    reopened.close();
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn interrupted_forget_only_takes_effect_when_the_record_disappears() {
    for (trigger, stage, removed) in [(b'F', "removing", false), (b'D', "removed", true)] {
        let review = Review::new();
        let key = review.slot.with_file_name("profile.key");
        let marker = review.slot.with_file_name("empty.version");
        let mut blank = review.open(false);
        blank.checkpoint(b'i', "empty");
        blank.read_reviewed();
        let (seed, original) = review.save();
        seed.close();
        let saved = fs::read(&review.slot).unwrap();
        let mut before = review.open(true);
        before.checkpoint(b'i', "available");
        let mut writer = review.restore();
        writer.checkpoint(trigger, stage);
        let generation = fs::read(&marker).unwrap();
        assert_eq!(generation.len(), 16);
        assert_eq!(
            fs::metadata(&marker).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(review.slot.try_exists().unwrap(), !removed);
        assert!(!review.slot.with_file_name("pending").try_exists().unwrap());
        writer.kill_and_wait();

        // Neither an earlier empty window nor the marker alone decides what
        // was committed. Reads never promote staging files or restart saving.
        blank.checkpoint(b's', "changed");
        blank.close();
        assert_eq!(fs::read(&marker).unwrap(), generation);
        if removed {
            before.checkpoint(b'l', "changed");
            before.close();
            assert!(!review.slot.try_exists().unwrap());
            let mut fresh = review.open(false);
            fresh.checkpoint(b'i', "empty");
            assert!(key.exists()); // killed before the separate key cleanup
            fresh.read_reviewed();
            fresh.checkpoint(b's', "saved");
            fresh.close();
        } else {
            assert_eq!(fs::read(&review.slot).unwrap(), saved);
            before.checkpoint(b'l', "loaded");
            before.close();
        }
        let mut reopened = review.restore();
        assert_eq!(reopened.read(), original);
        assert_eq!(
            reopened.work()["still_supported"],
            json!(["timeline.recorded"])
        );
        reopened.checkpoint(b'i', "attached");
        reopened.checkpoint(b'f', "forgotten");
        reopened.close();
        assert_ne!(fs::read(&marker).unwrap(), generation);
        assert!(!review.slot.exists() && !key.exists());
    }
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn unreadable_empty_version_is_not_a_fresh_profile() {
    let review = Review::new();
    let (mut first, expected) = review.save();
    first.checkpoint(b'f', "forgotten");
    first.close();
    let marker = review.slot.with_file_name("empty.version");
    for length in [0, 16, 17] {
        let broken = vec![0; length];
        fs::write(&marker, &broken).unwrap();
        let mut window = review.open(false);
        window.checkpoint(b'i', "unavailable");
        assert_eq!(window.read(), expected);
        window.close();
        assert_eq!(fs::read(&marker).unwrap(), broken);
        assert!(!review.slot.exists() && !review.slot.with_file_name("profile.key").exists());
    }
}

#[test]
#[ignore = "requires actual Avalonia desktop and local comparison and Lese helpers"]
fn stale_forget_cannot_delete_a_new_save_of_the_same_review() {
    let review = Review::new();
    let (mut stale, original) = review.save();
    let mut other = review.restore();
    other.checkpoint(b'f', "forgotten");
    other.close();

    let (replacement, expected) = review.save();
    assert_eq!(expected, original);
    replacement.close();
    let latest = fs::read(&review.slot).unwrap();
    stale.checkpoint(b'f', "changed");
    stale.close();
    assert_eq!(fs::read(&review.slot).unwrap(), latest);
    let mut reopened = review.restore();
    assert_eq!(reopened.read(), expected);
    reopened.close();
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
