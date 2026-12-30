use super::*;
use serde_json::json;
use std::path::Path;

// Read each authority directly over its own IPC socket, outside compare-live.
fn reference(socket: &Path, sample: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut cursor = None;
    let (authority, publication) = loop {
        assert!(Instant::now() < deadline, "reference read timed out");
        let response = send_request(socket, IPC, &request(cursor))
            .unwrap()
            .response;
        let ProtocolResponse::CaptureRead(read) = response else {
            panic!("expected an independent dns@1 read");
        };
        assert_eq!(read.cursor.runtime_id.as_str(), "dns");
        assert_eq!(read.cursor.revision, Revision(1));
        if let Some(publication) = read.publication {
            break (read.cursor.authority, json!(publication));
        }
        cursor = Some(read.cursor);
        std::thread::sleep(Duration::from_millis(10));
    };
    let source: Value = serde_json::from_str(sample).unwrap();
    let capture = &publication["observation"];
    let scope = source["capture"]["cgroup"].as_str().unwrap();
    assert_eq!(publication["generation"], "a".repeat(32));
    assert_eq!(capture["run_id"], "1801-825000");
    assert_eq!(capture["scope_sha256"], fixtures::sha256(scope));
    assert_eq!(capture["udp_port"], source["capture"]["udp_port"]);
    assert_eq!(capture["facts"]["first_ms"], source["facts"][0]["ts_ms"]);
    assert_eq!(capture["facts"]["last_ms"], source["facts"][1]["ts_ms"]);
    json!({
        "authority": authority, "runtime": "dns", "status": "accounted",
        "session": "observed", "capture": capture,
        "binding": {"expected_revision":"1", "status":"consistent", "generation":publication["generation"]}
    })
}

fn exercise(
    mut cli: Command,
    mut window: Option<pair::PairWindow>,
    (a, left): (&Target, &Value),
    (b, right): (&Target, &mut Value),
) {
    assert_ne!(left["authority"], right["authority"]);
    let mut read = |change: bool| {
        let (x, y) = (a.count(), b.count());
        let exit = if change { 3 } else { 0 };
        if change {
            b.change_on_next_read("b".repeat(32));
        }
        let first = invoke(&mut cli, exit);
        assert_eq!((a.count(), b.count()), (x + 5, y + 5));
        // The first fault was consumed. Arm a distinct transition for the open
        // window (or a second CLI invocation in the desktop-free regression).
        if change {
            b.change_on_next_read("c".repeat(32));
        }
        let second = match &mut window {
            Some(hub) => hub.read(),
            None => invoke(&mut cli, exit),
        };
        assert_eq!((a.count(), b.count()), (x + 10, y + 10));
        assert_eq!(second, first);
        first
    };
    let mut stable = read(false);
    assert_eq!(stable["assessment"], "overlapping_facts");
    assert_eq!(stable["timeline"]["overlap_ms"], 19);
    assert_eq!(&stable["left"], left);
    assert_eq!(&stable["right"], right);

    let gap = read(true);
    assert_eq!(gap["assessment"], "gaps");
    assert_eq!(&gap["left"], left);
    assert_eq!(gap["right"]["session"], "generation_mismatch");
    assert_eq!(gap["right"]["status"], "invalid");
    assert_eq!(gap["right"]["authority"], "");
    assert!(gap["right"]["capture"].is_null() && gap["right"]["binding"].is_null());
    assert_eq!(gap["timeline"]["right_gap"], "no_capture");
    assert!(gap["timeline"]["left_gap"].is_null());
    assert_eq!(gap["timeline"]["reported"], "unavailable");
    assert_eq!(gap["timeline"]["aligned"], "unavailable");
    assert!(gap["timeline"]["overlap_ms"].is_null());

    right["binding"]["generation"] = json!("c".repeat(32));
    stable["right"] = right.clone();
    assert_eq!(read(false), stable);
    if let Some(hub) = window {
        hub.close();
    }
}

#[test]
fn same_run_dns_at_one_follows_each_daemon_in_both_directions_and_recovers() {
    let a = Target::new(LEFT, Case::Stable);
    let b = Target::new(RIGHT, Case::Stable);
    let east = Daemon::new(&[("dns", &a)]);
    let west = Daemon::new(&[("dns", &b)]);
    let mut x = reference(&east.socket, LEFT);
    let mut y = reference(&west.socket, RIGHT);
    let compare = |primary: &Daemon, peer: &Daemon| {
        let mut cmd = local(primary, "dns@1", "dns@1");
        cmd.arg("--peer-socket")
            .arg(&peer.socket)
            .env("LESERPENT_PEER_IPC_TOKEN", IPC);
        cmd
    };
    exercise(compare(&east, &west), None, (&a, &x), (&b, &mut y));
    exercise(compare(&west, &east), None, (&b, &y), (&a, &mut x));
}

#[test]
#[ignore = "requires built leserpentd and an Avalonia desktop session"]
fn same_run_dns_at_one_cli_and_open_hub_each_observe_a_generation_change() {
    let daemon = std::env::var_os("LESERPENTD_PATH").expect("set LESERPENTD_PATH");
    let a = Target::authenticated(LEFT, Case::Stable);
    let b = Target::authenticated(RIGHT, Case::Stable);
    let east = fixtures::Temp::new();
    let west = fixtures::Temp::new();
    let peer = "test-issuer-peer-222222222222222222222222";
    let first = process::free_address();
    let _primary = process::start(&daemon, &east, TLS, &[("dns", &a)], first);
    let second = process::free_address();
    let _peer = process::start(&daemon, &west, peer, &[("dns", &b)], second);
    let mut x = reference(&east.0.join("sock"), LEFT);
    let mut y = reference(&west.0.join("sock"), RIGHT);
    let (e, w) = ((&east, first, TLS), (&west, second, peer));
    let (cli, hub) = remote_pair(&daemon, e, w, "dns@1");
    exercise(cli, Some(hub), (&a, &x), (&b, &mut y));
    let (cli, hub) = remote_pair(&daemon, w, e, "dns@1");
    exercise(cli, Some(hub), (&b, &y), (&a, &mut x));
}

#[test]
#[ignore = "requires built leserpentd, leserpent-lese and an Avalonia desktop session"]
fn continuation_rechecks_an_identical_interval_after_a_publication_change_between_reads() {
    let daemon = std::env::var_os("LESERPENTD_PATH").expect("set LESERPENTD_PATH");
    let a = Target::authenticated(LEFT, Case::Stable);
    let b = Target::authenticated(RIGHT, Case::Stable);
    let east = fixtures::Temp::new();
    let west = fixtures::Temp::new();
    let peer = "test-issuer-peer-222222222222222222222222";
    let first = process::free_address();
    let _primary = process::start(&daemon, &east, TLS, &[("dns", &a)], first);
    let second = process::free_address();
    let _peer = process::start(&daemon, &west, peer, &[("dns", &b)], second);
    let (mut cli, mut hub) =
        remote_pair(&daemon, (&east, first, TLS), (&west, second, peer), "dns@1");
    let mut expected = invoke(&mut cli, 0);
    assert_eq!(expected["timeline"]["overlap_ms"], 19);
    assert_eq!(expected["right"]["binding"]["generation"], "a".repeat(32));
    let mut verified = hub.read_reviewed();
    assert_eq!(verified["lese_harness"]["status"], "verified");
    verified.as_object_mut().unwrap().remove("lese_harness");
    assert_eq!(verified, expected);

    // Only the CLI sees the transition. For the Hub every visible value stays
    // identical, even when B returns to its original generation in the last step.
    for generation in ["b".repeat(32), "a".repeat(32)] {
        b.change_on_next_read(generation.clone());
        let during = invoke(&mut cli, 3);
        assert_eq!(during["right"]["session"], "generation_mismatch");
        expected["right"]["binding"]["generation"] = generation.into();
        assert_eq!(invoke(&mut cli, 0), expected);
        assert_eq!(hub.read(), expected);
        let counts = (a.count(), b.count());
        let interval = json!(["timeline.recorded"]);
        let mut work = json!({
            "schema_version":1, "unchanged_sources":["A"], "still_supported":[],
            "checked_now":[], "pending":interval, "no_longer_checkable":[]
        });
        assert_eq!(hub.work(), work);
        work["checked_now"] = interval.clone();
        work["pending"] = json!([]);
        assert_eq!(hub.continue_checks(), work);
        assert_eq!((a.count(), b.count()), counts);

        // One unchanged reread can now reuse the newly checked interval.
        assert_eq!(hub.read(), expected);
        work["unchanged_sources"] = json!(["A", "B"]);
        work["still_supported"] = interval;
        work["checked_now"] = json!([]);
        assert_eq!(hub.work(), work);
        assert_eq!((a.count(), b.count()), (counts.0 + 5, counts.1 + 5));
    }
    hub.close();
}
