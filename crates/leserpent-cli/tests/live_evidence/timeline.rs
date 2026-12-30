use super::{
    Case, Daemon, LEFT, RIGHT, TLS, Target, Value, fixtures, invoke, local, pair_clients, process,
};
use serde_json::json;

// Change recorded event time independently of the collector's clock.
fn running(source: &str, shift: i64) -> String {
    let mut export: Value = serde_json::from_str(source).unwrap();
    export["capture"]["state"] = json!("running");
    export["capture"]["final_accounted"] = json!(false);
    let start = export["facts"][0]["ts_ms"].as_i64().unwrap() + shift;
    export["facts"] = json!([{"ts_ms":start},{"ts_ms":start+12000}]);
    export.to_string()
}

fn assert_band(t: &Value, offset: i64) {
    let band = &t["clock_b_minus_a_ms"];
    assert!(band["read_elapsed_ms"].as_u64().unwrap() <= 8000);
    assert!(band["min"].as_i64().unwrap() <= offset);
    assert!(band["max"].as_i64().unwrap() >= offset);
    assert_eq!(
        band["direction"],
        if offset > 0 { "b_ahead" } else { "b_behind" }
    );
    assert_eq!(t["causality"], "not_established");
}

#[test]
fn clock_delta_can_reverse_the_raw_reading_without_changing_accounting_or_adding_requests() {
    let a = Target::new(&running(LEFT, 0), Case::ClockDelta(0));
    let b = Target::new(&running(RIGHT, 24000), Case::ClockDelta(24000));
    let early = Target::new(&running(RIGHT, 0), Case::ClockDelta(24000));
    let old = Target::new(&running(RIGHT, 24000), Case::Stable);
    let daemon = Daemon::new(&[("a", &a), ("b", &b), ("early", &early), ("old", &old)]);
    let read = |x, y| invoke(&mut local(&daemon, x, y), 3);
    let result = read("a", "b");
    assert_eq!(result["assessment"], "gaps");
    let t = &result["timeline"];
    assert_band(t, 24000);
    assert_eq!(t["reported"], "a_before_b");
    assert_eq!(t["separation_ms"], 12016);
    assert_eq!(t["aligned"], "overlap");
    assert_eq!((a.count(), b.count()), (5, 5));
    let reversed = read("b", "a");
    assert_band(&reversed["timeline"], -24000);
    assert_eq!(reversed["timeline"]["aligned"], "overlap");
    let shifted = read("a", "early");
    assert_eq!(shifted["timeline"]["reported"], "overlap");
    assert_eq!(shifted["timeline"]["aligned"], "b_before_a");
    let unmeasured = read("a", "old");
    assert_eq!(unmeasured["timeline"]["aligned"], "unknown_clock");
    assert!(unmeasured["timeline"]["clock_b_minus_a_ms"].is_null());
    assert_eq!(unmeasured["right"]["session"], "observed");
}

#[test]
#[ignore = "requires built leserpentd, sibling leserpent-lese and a desktop session"]
fn restart_reuses_only_the_recorded_interval_and_measures_clock_again() {
    let daemon = std::env::var_os("LESERPENTD_PATH").unwrap();
    let a = Target::authenticated(&running(LEFT, 0), Case::ClockDelta(0));
    let b = Target::authenticated(&running(RIGHT, -24000), Case::ClockDelta(-24000));
    let east = fixtures::Temp::new();
    let west = fixtures::Temp::new();
    let profile = fixtures::Temp::empty();
    let peer = "test-issuer-peer-222222222222222222222222";
    let first = process::free_address();
    let _east = process::start(&daemon, &east, TLS, &[("dns", &a)], first);
    let second = process::free_address();
    let _west = process::start(&daemon, &west, peer, &[("dns", &b)], second);
    let open = || {
        super::remote_pair_with_review(
            &daemon,
            (&east, first, TLS),
            (&west, second, peer),
            "dns@1",
            &profile.0,
        )
        .1
    };
    let mut initial = open();
    assert_band(&initial.read_reviewed()["timeline"], -24000);
    assert_eq!(
        initial.work()["checked_now"],
        json!(["timeline.recorded", "timeline.clock"])
    );
    initial.checkpoint(b's', "saved");
    initial.close();

    let mut expected = json!({
        "schema_version":1, "unchanged_sources":["A","B"], "still_supported":["timeline.recorded"],
        "checked_now":[], "pending":["timeline.clock"], "no_longer_checkable":[]
    });
    let mut second = open();
    second.checkpoint(b'l', "loaded");
    assert_eq!((a.count(), b.count()), (5, 5));
    assert_band(&second.read()["timeline"], -24000);
    assert_eq!(second.work(), expected);
    expected["checked_now"] = json!(["timeline.clock"]);
    expected["pending"] = json!([]);
    assert_eq!(second.continue_checks(), expected);
    second.close();
    assert_eq!((a.count(), b.count()), (10, 10));

    let mut third = open();
    third.checkpoint(b'l', "loaded");
    assert_eq!(third.continue_restored(), expected);
    assert_eq!((a.count(), b.count()), (15, 15));
    third.close();
}

#[test]
#[ignore = "requires built leserpentd, sibling leserpent-lese and a desktop session"]
fn takeover_discards_the_late_clock_receipt_and_hand_back_rereads_each_source_once() {
    let daemon = std::env::var_os("LESERPENTD_PATH").expect("set LESERPENTD_PATH");
    let a = Target::authenticated(&running(LEFT, 0), Case::ClockDelta(0));
    let b = Target::authenticated(&running(RIGHT, -24000), Case::ClockDelta(-24000));
    let east = fixtures::Temp::new();
    let west = fixtures::Temp::new();
    let peer_token = "test-issuer-peer-222222222222222222222222";
    let first = process::free_address();
    let _primary = process::start(&daemon, &east, TLS, &[("dns", &a)], first);
    let second = process::free_address();
    let _peer = process::start(&daemon, &west, peer_token, &[("dns", &b)], second);
    let (_, mut window) = pair_clients(&daemon, peer_token, (&east, first), (&west, second));

    assert_band(&window.read_reviewed()["timeline"], -24000);
    assert_band(&window.read()["timeline"], -24000);
    let mut expected = json!({
        "schema_version":1, "unchanged_sources":["A","B"], "still_supported":["timeline.recorded"],
        "checked_now":[], "pending":["timeline.clock"], "no_longer_checkable":[]
    });
    assert_eq!(window.work(), expected);
    assert_eq!((a.count(), b.count()), (10, 10));

    // The held clock receipt returns after takeover and drains before "taken".
    window.checkpoint(b't', "taken");
    assert_eq!(window.work(), expected);
    window.checkpoint(b'y', "why:recorded=span,clock=clock");
    assert_eq!((a.count(), b.count()), (10, 10));

    expected["checked_now"] = json!(["timeline.clock"]);
    expected["pending"] = json!([]);
    assert_eq!(window.hand_back(), expected);
    window.checkpoint(b'y', "why:recorded=span,clock=clock");
    assert_eq!((a.count(), b.count()), (15, 15));
    assert_eq!(window.work(), expected);
    window.close();
}

#[test]
#[ignore = "requires built leserpentd, sibling leserpent-lese and a desktop session"]
fn hub_and_cli_measure_fresh_intervals_and_clear_them_on_disconnect() {
    let daemon = std::env::var_os("LESERPENTD_PATH").expect("set LESERPENTD_PATH");
    let a = Target::authenticated(&running(LEFT, 0), Case::ClockDelta(0));
    let b = Target::authenticated(&running(RIGHT, -24000), Case::ClockDelta(-24000));
    let east = fixtures::Temp::new();
    let west = fixtures::Temp::new();
    let peer_token = "test-issuer-peer-222222222222222222222222";
    let first = process::free_address();
    let _primary = process::start(&daemon, &east, TLS, &[("dns", &a)], first);
    let second = process::free_address();
    let peer = process::start(&daemon, &west, peer_token, &[("dns", &b)], second);
    let (mut cmd, mut window) = pair_clients(&daemon, peer_token, (&east, first), (&west, second));
    cmd.args(["--lese-harness", "timeline"]);
    let mut cli = invoke(&mut cmd, 3);
    assert_eq!((a.count(), b.count()), (5, 5));
    let mut hub = window.read_reviewed();
    assert_eq!(cli["lese_harness"]["status"], "verified");
    assert_eq!(cli["lese_harness"], hub["lese_harness"]);
    assert_eq!((a.count(), b.count()), (10, 10));
    for result in [&mut cli, &mut hub] {
        let t = &mut result["timeline"];
        assert_band(t, -24000);
        assert_eq!(t["reported"], "b_before_a");
        assert_eq!(t["aligned"], "overlap");
        // The two clients did not take their samples at the same instant.
        t["clock_b_minus_a_ms"].take();
    }
    assert_eq!(cli, hub);
    let planned = window.read_proposed("timeline.clock");
    assert_band(&planned["timeline"], -24000);
    assert_eq!(planned["timeline"]["aligned"], "overlap");
    assert_eq!(planned["assessment"], "gaps");
    assert_eq!(
        window.work(),
        json!({
            "schema_version":1, "unchanged_sources":["A","B"], "still_supported":["timeline.recorded"],
            "checked_now":["timeline.clock"], "pending":[], "no_longer_checkable":[]
        })
    );
    assert_eq!((a.count(), b.count()), (15, 15));
    drop(peer);
    let mut gap = invoke(&mut cmd, 3);
    assert_eq!(gap["timeline"]["right_gap"], "no_capture");
    assert!(gap["timeline"]["clock_b_minus_a_ms"].is_null());
    assert_eq!(gap["timeline"]["aligned"], "unavailable");
    assert_eq!(gap["lese_harness"]["status"], "verified");
    assert_eq!(window.read_reviewed(), gap);
    assert_eq!(
        window.work(),
        json!({
            "schema_version":1, "unchanged_sources":["A"], "still_supported":[],
            "checked_now":["timeline.gap_b"], "pending":[],
            "no_longer_checkable":["timeline.recorded","timeline.clock"]
        })
    );
    assert_eq!((a.count(), b.count()), (25, 15));
    gap.as_object_mut().unwrap().remove("lese_harness");
    assert_eq!(window.read_proposed("timeline.gap_b"), gap);
    assert_eq!(window.work()["checked_now"], json!(["timeline.gap_b"]));
    assert_eq!(window.work()["still_supported"], json!([]));
    assert_eq!((a.count(), b.count()), (30, 15));
    window.close();
}
