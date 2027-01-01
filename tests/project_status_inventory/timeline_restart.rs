use serde_json::{Value, json};

fn record() -> Value {
    serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_timeline_restart_20261230.json"
    ))
    .unwrap()
}

#[test]
fn reopening_is_not_a_transfer_of_review_authority_or_a_release() {
    let data = record();
    assert_eq!(data["status"], "local_working_tree");
    let launch = &data["launch"];
    assert_eq!(launch["launcher_stdout_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(
        launch["launcher_stdout_sha256"],
        launch["resolved_stdout_sha256"]
    );
    assert_eq!(launch["launcher_stderr_bytes"], 0);
    assert_eq!(launch["resolved_stderr_bytes"], 0);
    assert!(
        launch["markers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line.as_str().unwrap().contains("proposal_discarded=true"))
    );
    let rules = &data["rules"];
    for key in [
        "automatic_save_default",
        "authority_restored",
        "progress_is_an_answer",
        "unapproved_proposal_restored",
    ] {
        assert_eq!(rules[key], false, "{key}");
    }
    assert_eq!(rules["checks_after_restore_before_reread"], 0);
    assert_eq!(rules["model_requests"], 0);
    assert!(!data["not_verified"].as_array().unwrap().is_empty());
}

#[test]
fn restart_record_distinguishes_reselection_interruption_and_fresh_reads() {
    let data = record();
    let saved = &data["offline"];
    let points = |source: &str| {
        let sample: Value = serde_json::from_str(source).unwrap();
        let facts = sample["facts"].as_array().unwrap();
        (
            facts.first().unwrap()["ts_ms"].as_u64().unwrap(),
            facts.last().unwrap()["ts_ms"].as_u64().unwrap(),
        )
    };
    let (start_a, end_a) = points(include_str!("../../docs/examples/dns-saved-a.json"));
    let (start_b, end_b) = points(include_str!("../../docs/examples/dns-saved-b.json"));
    assert!(end_a < end_b);
    assert_eq!(saved["overlap_ms"], end_a.min(end_b) - start_a.max(start_b));
    let edit = &saved["edited_before_normal_close"];
    assert_eq!(edit["cutoff_ms"], end_a + 1);
    assert_eq!(edit["kept"], json!(["timeline.recorded"]));
    assert_eq!(edit["checked_now"], json!(["timeline.gap_a"]));
    let absent = &saved["edited_after_restore_without_evaluator"];
    assert_eq!(absent["cutoff_ms"], edit["cutoff_ms"]);
    assert_eq!(absent["kept"], edit["kept"]);
    assert_eq!(absent["pending_after_continue"], edit["checked_now"]);
    assert_eq!(
        absent["checked_after_helper_returned_and_app_reopened"],
        absent["pending_after_continue"]
    );
    let replaced = &saved["reselected_same_file_b"];
    assert_eq!(replaced["unchanged_sources"], json!(["A"]));
    assert_eq!(replaced["kept"], edit["checked_now"]);
    assert_eq!(replaced["checked_now"], edit["kept"]);
    let killed = &saved["killed_with_reply_held"];
    assert_eq!(killed["cutoff_ms"], end_b + 1);
    assert_eq!(
        killed["kept"],
        json!(["timeline.recorded", "timeline.gap_a"])
    );
    assert_eq!(killed["pending"], json!(["timeline.gap_b"]));
    assert_eq!(killed["checked_now_on_continue"], killed["pending"]);
    assert_eq!(killed["pending_on_next_restart"], json!([]));
    assert_eq!(saved["missing_b"]["no_longer_checkable"], edit["kept"]);

    // The same cutoff interrupted before any gap receipt cannot recover
    // the longer confirmed prefix from the held-second-reply experiment.
    let races: Value = serde_json::from_str(include_str!(
        "../../project/status/evidence/leserpent_review_checkpoint_races_20270101.json"
    ))
    .unwrap();
    assert_eq!(races["status"], "local_working_tree");
    let shared = &races["shared_profile"];
    assert_eq!(shared["draft_ms"], end_a + 1);
    let staged = &shared["before_replace"];
    assert_eq!(staged.get("since_ms"), Some(&Value::Null));
    assert_eq!(staged["staging_promoted"], false);
    assert_eq!(staged["pending"], json!([]));
    let committed = &shared["after_replace_before_ack"];
    assert_eq!(committed["since_ms"], end_b + 1);
    assert_eq!(committed["kept"], edit["kept"]);
    assert_eq!(staged["kept"], committed["kept"]);
    assert_eq!(
        committed["pending"],
        json!(["timeline.gap_a", "timeline.gap_b"])
    );
    assert_eq!(committed["checked_on_continue"], committed["pending"]);
    assert_eq!(committed["pending_on_next_restart"], json!([]));

    let local = &data["local_sessions"];
    assert_eq!(local["before_restore"], json!([5, 5]));
    assert_eq!(local["after_restore"], local["before_restore"]);
    assert_eq!(local["after_reread"], json!([10, 10]));
    assert_eq!(local["after_rejected_replacement"], json!([10, 10, 0]));
    assert_eq!(local["after_changed_generation_read"], json!([25, 15, 10]));
    assert_eq!(
        local["after_local_continue"],
        local["after_changed_generation_read"]
    );
    assert_eq!(local["unchanged_after_generation_change"], json!(["B"]));
    assert_eq!(local["rechecked"], json!(["timeline.recorded"]));
    assert_eq!(local["clock_trial"]["kept"], json!(["timeline.recorded"]));
    assert_eq!(
        local["clock_trial"]["checked_now"],
        json!(["timeline.clock"])
    );
}
