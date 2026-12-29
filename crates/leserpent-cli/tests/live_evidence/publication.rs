//! One real Hub window reading saved files only. No daemon service or network.
use super::*;
use std::fs;
use std::path::{Path, PathBuf};

fn open(app: &Path, daemon: &Path, left: &Path, right: &Path) -> pair::PairWindow {
    pair::PairWindow::open(
        Command::new(app)
            .env("LESERPENT_DAEMON_PATH", daemon)
            .env_remove("LESERPENT_REMOTE_TOKEN")
            .env_remove("LESERPENT_IPC_TOKEN")
            .arg("--verify-saved-evidence-pair")
            .arg(left)
            .arg(right),
    )
}

fn compare(exe: &Path, left: &Path, right: &Path) -> Command {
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
    let dir = fixtures::Temp::empty();
    let left = dir.0.join("a.json");
    let right = dir.0.join("b.json");
    fs::write(&left, LEFT).unwrap();
    fs::write(&right, RIGHT).unwrap();
    let mut window = open(
        Path::new(&std::env::var_os("LESERPENT_AVALONIA_PATH").expect("desktop path")),
        Path::new(&std::env::var_os("LESERPENTD_PATH").expect("helper path")),
        &left,
        &right,
    );
    let mut check = |exit, review| {
        let mut cli = compare(Path::new(env!("CARGO_BIN_EXE_leserpent")), &left, &right);
        let hub = if review {
            cli.args(["--lese-harness", "timeline"]);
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
    let record: Value = serde_json::from_str(include_str!(
        "../../../../project/status/evidence/gewyvern_publication_20261229.json"
    ))
    .unwrap();
    for case in record["cases"].as_array().unwrap() {
        let status = &case["snapshot"];
        fs::write(&right, status.to_string()).unwrap();
        let current = check(3, false);
        assert_eq!(current["left"], initial["left"]);
        assert_eq!(current["right"]["capture"]["run_id"], status["run_id"]);
        let (outcome, source, gap) = if status["state"] == "failed" {
            ("gaps", "failed", "failed")
        } else if status["incomplete"].as_bool().unwrap() {
            ("gaps", "incomplete", "incomplete")
        } else {
            ("unknown_span", "accounted", "status_only")
        };
        assert_eq!(current["assessment"], outcome);
        assert_eq!(current["right"]["status"], source);
        assert_eq!(current["timeline"]["right_gap"], gap);
        assert_eq!(current["timeline"]["reported"], "unavailable");
        assert!(current["timeline"]["overlap_ms"].is_null());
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
    let mut window = open(&app, &daemon, &left, &right);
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
    // Change only our private fixture. No application or installed helper is moved.
    fs::copy(helper.with_file_name("leserpent-lese"), &evaluator).unwrap();
    let verified = window.read_reviewed();
    assert_eq!(verified["lese_harness"]["status"], "verified");
    assert_eq!(verified, invoke(&mut request, 0));
    fs::remove_file(evaluator).unwrap();
    assert_eq!(invoke(&mut request, 2), missing);
    assert_eq!(window.read_without_evaluator(), initial);
    assert_eq!(window.read(), initial);
    window.close();
}
