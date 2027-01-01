//! Real Hub windows reading saved files only. No daemon service or network.
use super::*;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "../support/publication.rs"]
mod replay_cases;

fn desktop(app: &Path, daemon: Option<&Path>) -> Command {
    let mut command = Command::new(app);
    command
        .env_remove("LESERPENT_DAEMON_PATH")
        .env_remove("LESERPENTD_PATH")
        .env_remove("LESERPENT_REMOTE_TOKEN")
        .env_remove("LESERPENT_VERIFY_REVIEW_DIR")
        .env_remove("LESERPENT_IPC_TOKEN")
        .env_remove("OPENAI_API_KEY");
    if let Some(path) = daemon {
        command.env("LESERPENT_DAEMON_PATH", path);
    }
    command
}

fn open(app: &Path, daemon: Option<&Path>, left: &Path, right: &Path) -> pair::PairWindow {
    pair::PairWindow::open(
        desktop(app, daemon)
            .arg("--verify-saved-evidence-pair")
            .arg(left)
            .arg(right),
    )
}

#[test]
#[ignore = "requires the Avalonia desktop and local leserpentd/leserpent-lese executables"]
fn handoff_rechecks_the_new_selection_without_reusing_approval() {
    let app = PathBuf::from(std::env::var_os("LESERPENT_AVALONIA_PATH").expect("desktop path"));
    let daemon = PathBuf::from(std::env::var_os("LESERPENTD_PATH").expect("helper path"));
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");
    let dir = fixtures::Temp::empty();
    let log = dir.0.join("handoff.txt");
    let mut gui = process::Process(
        desktop(&app, Some(&daemon))
            .arg("--verify-saved-evidence-window")
            .args(
                [
                    "dns-saved-a.json",
                    "dns-saved-b.json",
                    "dns-binding-a.json",
                    "dns-binding-b.json",
                    "dns-overlap.lese",
                ]
                .map(|file| examples.join(file)),
            )
            .stdout(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while gui.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "Hub handoff timed out");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(gui.0.wait().unwrap().success());
    let output = fs::read_to_string(log).unwrap();
    for marker in [
        "Saved handoff layout: samples=32 width=420",
        "Saved review inputs: samples=32 width=420 labels=true errors=true",
        "Saved review reasons: samples=32 width=420 cutoff=true expanded=true retained=true",
        "Saved explanation keyboard: reverse_tab=true named=true space=true returned=true idle=true",
        "Saved review feedback: cutoff_preserved=true utc=true corrected=true summary_visible=true",
        "Saved review keyboard: f6=true returned=true offscreen_safe=true space_guard=true manual_exit=true",
        "Saved review reading: superseded_silent=true verified_offscreen=true pane_retained=true",
        "Saved restart layout: empty=32 available=32 incomplete=32 width=420 messages=7",
        "Shared review: receipt_retained=true edit_close_orders=2 stale_restore_rejected=2 busy_not_failure=true queued_close=true interleaved_open=2",
        "Saved bound restart: windows=3 records=true rule_reread=true revision_changed=true forgotten=true proposal_discarded=true",
        "Saved continuation layout: edit=32 pending=32 checked=32 width=420",
        "Saved continuation feedback: invalid_focused=true progress_visible=true unverified_visible=true reading_preserved=true",
        "Saved takeover layout: ready=32 manual=32 width=420",
        "Saved takeover: first_read=true invalid_edit=true retaken=true prefix_kept=true manual_inspection=true scope_retired=true ended_without_running=true unverified_stopped=true",
        "Saved retake: late_success_and_failure=true early_release=false",
        "Saved planner takeover: late_discarded=true preview_discarded=true approval_retired=true replay_rejected=true remaining_only=true provider=memory calls=1",
        "Saved takeover close: pending_preview_discarded=true conflict_retained=true",
        "Saved manual inspection: first_read=true resume_visible=true cleared_history_not_new=true",
        "Saved continuation ownership: cleared_offer=true replaced_visit_retired=true independent_visit_preserved=true",
        "Saved reselection: held_valid_read=true missing_b=true restored_b=true late_discarded=true fresh_review=true",
        "Saved bindings: records=true revision=true clear=true compact=true",
        "Saved continuation: cutoff_kept=recorded pending=gap_a scoped=true retired=true reselect=true partial=true rejected_receipt=true remaining_only=true rule_independent=true whole_separate=true provider=memory",
        "Saved handoff: previous=1 collapsed=true reselect_handler=true simulated_picker=true cancelled=true stale_read_discarded=true combined=true superseded_review=true gap_preserved=true cleared=true closed=true model_requests=0",
    ] {
        assert!(output.lines().any(|line| line == marker), "{marker}");
    }
    for private in [
        "dns-saved-",
        "dns-binding-",
        "dns-overlap.lese",
        "visit_id",
        "read_id",
    ] {
        assert!(!output.contains(private));
    }
}

pub(super) fn compare(exe: &Path, left: &Path, right: &Path) -> Command {
    let mut cli = Command::new(exe);
    cli.env_clear()
        .args(["--json", "evidence", "compare", "A/runtime"])
        .arg(left)
        .arg("B/runtime")
        .arg(right);
    cli
}

#[test]
#[ignore = "requires the Avalonia desktop and sibling leserpentd/leserpent-lese executables"]
fn saved_publications_replacing_one_file_match_the_cli_in_one_window() {
    let app = PathBuf::from(std::env::var_os("LESERPENT_AVALONIA_PATH").expect("desktop path"));
    let installed = std::env::var_os("LESERPENT_PUBLICATION_CLI").map(PathBuf::from);
    let absent = std::env::var_os("LESERPENT_PUBLICATION_NO_EVALUATOR");
    let (cli, daemon) = if let Some(cli) = installed {
        if let Some(flag) = &absent {
            assert_eq!(flag, "1", "explicit opt-in for the separate negative trial");
        }
        assert!(app.with_file_name("leserpentd").is_file());
        for exe in [&app, &cli] {
            assert!(
                exe.is_absolute() && exe.is_file(),
                "expected installed executable"
            );
            let helper = exe.canonicalize().unwrap().with_file_name("leserpent-lese");
            assert_eq!(helper.try_exists().unwrap(), absent.is_none(), "{helper:?}");
        }
        (cli, None)
    } else {
        assert!(absent.is_none(), "missing LESERPENT_PUBLICATION_CLI");
        let helper = std::env::var_os("LESERPENTD_PATH").expect("helper path");
        (
            PathBuf::from(env!("CARGO_BIN_EXE_leserpent")),
            Some(PathBuf::from(helper)),
        )
    };
    for cases in replay_cases::load() {
        replay(&cases, &app, daemon.as_deref(), &cli, absent.is_some());
    }
}

fn replay(
    cases: &[replay_cases::Case],
    app: &Path,
    daemon: Option<&Path>,
    exe: &Path,
    absent: bool,
) {
    assert!(cases.len() <= 6, "pair probe command budget");
    let dir = fixtures::Temp::empty();
    let left = dir.0.join("a.json");
    let right = dir.0.join("b.json");
    fs::write(&left, LEFT).unwrap();
    fs::write(&right, RIGHT).unwrap();
    let mut window = open(app, daemon, &left, &right);
    let mut check = |exit, review| {
        let mut cli = compare(exe, &left, &right);
        let hub = if review {
            cli.args(["--lese-harness", "timeline"]);
            if absent {
                let unchanged = window.read_without_evaluator();
                let mut report = invoke(&mut cli, 2);
                let failure = report
                    .as_object_mut()
                    .unwrap()
                    .remove("lese_harness")
                    .unwrap();
                assert_eq!(failure["status"], "unavailable");
                assert_eq!(report, unchanged);
                return unchanged;
            }
            let verified = window.read_reviewed();
            assert_eq!(verified["lese_harness"]["status"], "verified");
            verified
        } else {
            window.read()
        };
        assert_eq!(hub, invoke(&mut cli, exit));
        hub
    };
    let initial = check(0, false);
    assert_eq!(initial["timeline"]["overlap_ms"], 19);
    for case in cases {
        fs::write(&right, case.snapshot.to_string()).unwrap();
        let current = check(3, false);
        assert_eq!(current["left"], initial["left"]);
        case.check_report(&current);
        let mut reviewed = check(3, true);
        reviewed.as_object_mut().unwrap().remove("lese_harness");
        assert_eq!(reviewed, current);
    }
    fs::remove_file(&right).unwrap();
    let missing = check(3, false);
    assert_eq!(missing["left"], initial["left"]);
    assert_eq!(missing["right"]["status"], "missing");
    assert_eq!(missing["assessment"], "gaps");
    assert_eq!(missing["timeline"]["right_gap"], "no_capture");
    assert!(missing["right"]["capture"].is_null());
    fs::write(&right, RIGHT).unwrap();
    assert_eq!(check(0, false), initial);
    window.close();
}

#[test]
#[ignore = "requires the desktop and local leserpentd/leserpent-lese executables"]
fn continuation_uses_current_evidence_not_same_path_run_or_duration() {
    let app = PathBuf::from(std::env::var_os("LESERPENT_AVALONIA_PATH").expect("desktop path"));
    let daemon = PathBuf::from(std::env::var_os("LESERPENTD_PATH").expect("helper path"));
    let dir = fixtures::Temp::empty();
    let left = dir.0.join("a.json");
    let right = dir.0.join("b.json");
    fs::write(&left, LEFT).unwrap();
    fs::write(&right, RIGHT).unwrap();
    let mut window = open(&app, Some(&daemon), &left, &right);
    let cli = || compare(Path::new(env!("CARGO_BIN_EXE_leserpent")), &left, &right);
    let original = invoke(&mut cli(), 0);
    let mut reviewed = window.read_reviewed();
    assert_eq!(reviewed["lese_harness"]["status"], "verified");
    reviewed.as_object_mut().unwrap().remove("lese_harness");
    assert_eq!(reviewed, original);
    assert_eq!(window.read(), original);
    let interval = serde_json::json!(["timeline.recorded"]);
    let gap = serde_json::json!(["timeline.gap_b"]);
    let mut work = serde_json::json!({
        "schema_version":1, "unchanged_sources":["A","B"], "still_supported":interval,
        "checked_now":[], "pending":[], "no_longer_checkable":[]
    });
    assert_eq!(window.work(), work);

    // Change only the scope. The operator choices, run, fact spans and every
    // displayed timeline row are equal, but a two-source claim must be checked.
    let mut changed: Value = serde_json::from_str(RIGHT).unwrap();
    changed["capture"]["cgroup"] = "/sys/fs/cgroup/demo-west-second".into();
    fs::write(&right, changed.to_string()).unwrap();
    let newer = invoke(&mut cli(), 0);
    assert_eq!(newer["timeline"], original["timeline"]);
    let capture = &newer["right"]["capture"];
    assert_eq!(capture["run_id"], original["right"]["capture"]["run_id"]);
    assert_ne!(
        capture["scope_sha256"],
        original["right"]["capture"]["scope_sha256"]
    );
    assert_eq!(window.read(), newer);
    work["unchanged_sources"] = serde_json::json!(["A"]);
    work["still_supported"] = serde_json::json!([]);
    work["pending"] = interval.clone();
    assert_eq!(window.work(), work);
    work["pending"] = serde_json::json!([]);
    work["checked_now"] = interval.clone();
    assert_eq!(window.continue_checks(), work);

    // Two identical no_capture labels are not evidence of a stable publication.
    fs::remove_file(&right).unwrap();
    let missing = invoke(&mut cli(), 3);
    assert_eq!(missing["timeline"]["right_gap"], "no_capture");
    work["no_longer_checkable"] = interval;
    for _ in 0..2 {
        assert_eq!(window.read(), missing);
        work["checked_now"] = serde_json::json!([]);
        work["pending"] = gap.clone();
        assert_eq!(window.work(), work);
        work["checked_now"] = gap.clone();
        work["pending"] = serde_json::json!([]);
        assert_eq!(window.continue_checks(), work);
        work["no_longer_checkable"] = serde_json::json!([]);
    }
    window.close();
}

#[test]
#[ignore = "requires an unbundled Avalonia desktop and local leserpentd/leserpent-lese binaries"]
fn absent_evaluator_preserves_results_and_restoring_it_recovers_in_place() {
    let app = PathBuf::from(std::env::var_os("LESERPENT_AVALONIA_PATH").expect("desktop path"));
    let helper = PathBuf::from(std::env::var_os("LESERPENTD_PATH").expect("helper path"));
    assert!(
        !app.with_file_name("leserpent-lese").try_exists().unwrap(),
        "use an unbundled desktop"
    );
    let dir = fixtures::Temp::empty();
    let cli = dir.0.join("leserpent");
    let daemon = dir.0.join("leserpentd");
    let evaluator = dir.0.join("leserpent-lese");
    fs::copy(env!("CARGO_BIN_EXE_leserpent"), &cli).unwrap();
    fs::copy(&helper, &daemon).unwrap();
    let left = dir.0.join("a.json");
    let right = dir.0.join("b.json");
    fs::write(&left, LEFT).unwrap();
    fs::write(&right, RIGHT).unwrap();
    let reopen = || {
        pair::PairWindow::open(
            desktop(&app, Some(&daemon))
                .env("LESERPENT_VERIFY_REVIEW_DIR", &dir.0)
                .arg("--verify-saved-evidence-pair")
                .arg(&left)
                .arg(&right),
        )
    };
    let mut window = reopen();
    let mut request = compare(&cli, &left, &right);
    let initial = invoke(&mut request, 0);
    assert_eq!(window.read(), initial);
    request.args(["--lese-harness", "timeline"]);
    let mut unavailable = invoke(&mut request, 2);
    let missing = unavailable.clone();
    let failure = unavailable
        .as_object_mut()
        .unwrap()
        .remove("lese_harness")
        .unwrap();
    assert_eq!(failure["status"], "unavailable");
    assert_eq!(unavailable, initial);
    assert_eq!(window.read_without_evaluator(), initial);
    let waiting = window.work();
    assert_eq!(waiting["pending"], serde_json::json!(["timeline.recorded"]));
    assert_eq!(window.continue_checks(), waiting);
    // Change only our private fixture. No application or installed helper is moved.
    fs::copy(helper.with_file_name("leserpent-lese"), &evaluator).unwrap();
    let resumed = window.continue_checks();
    assert_eq!(resumed["pending"], serde_json::json!([]));
    assert_eq!(resumed["checked_now"], waiting["pending"]);
    let verified = window.read_reviewed();
    assert_eq!(verified["lese_harness"]["status"], "verified");
    assert_eq!(verified, invoke(&mut request, 0));
    window.checkpoint(b's', "saved");
    fs::remove_file(&evaluator).unwrap();
    assert_eq!(invoke(&mut request, 2), missing);
    assert_eq!(window.read_without_evaluator(), initial);
    assert_eq!(window.read(), initial);
    window.close();

    // Intervene after restore, before the first reread. The evaluator is
    // still missing and cannot take credit for A's newly visible gap.
    let mut waiting = reopen();
    waiting.checkpoint(b'l', "loaded");
    waiting.checkpoint(b'd', "edited");
    let current = waiting.read();
    assert_eq!(current["timeline"]["overlap_ms"], 19);
    assert_eq!(current["timeline"]["left_gap"], "before_cutoff");
    let mut work = serde_json::json!({
        "schema_version":1, "unchanged_sources":["A","B"], "still_supported":["timeline.recorded"],
        "checked_now":[], "pending":["timeline.gap_a"], "no_longer_checkable":[]
    });
    assert_eq!(waiting.work(), work);
    assert_eq!(waiting.continue_checks(), work);
    waiting.close();

    fs::copy(helper.with_file_name("leserpent-lese"), &evaluator).unwrap();
    let mut last = reopen();
    last.checkpoint(b'l', "loaded");
    work["checked_now"] = work["pending"].take();
    work["pending"] = serde_json::json!([]);
    assert_eq!(last.continue_restored(), work);
    last.close();
}
