#![cfg(unix)]

#[path = "live_evidence/fixtures.rs"]
mod fixtures;
#[path = "live_evidence/pair.rs"]
mod pair;
#[path = "live_evidence/process.rs"]
mod process;
#[path = "live_evidence/publication.rs"]
mod publication;
#[path = "live_evidence/restart.rs"]
mod restart;
#[path = "live_evidence/restart_live.rs"]
mod restart_live;
#[path = "live_evidence/same_name.rs"]
mod same_name;
#[path = "live_evidence/takeover.rs"]
mod takeover;
#[path = "live_evidence/timeline.rs"]
mod timeline;

use std::process::Command;
use std::time::{Duration, Instant};

use fixtures::{ADMIN, Case, Daemon, IPC, LEFT, RIGHT, TLS, Target};
use leserpent_adapters::GewyvernTarget;
use leserpent_cli::{HttpsClient, send_request};
use leserpent_domain::{CAPABILITY_RUNTIME_READ, CapabilitySet, Principal, Revision, RuntimeId};
use leserpent_protocol::{
    PROTOCOL_SCHEMA_VERSION, ProtocolRequest, ProtocolResponse, RequestEnvelope,
    saved_evidence::session::{CaptureCursor, CaptureReadRequest},
};
use serde_json::Value;

fn command() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_leserpent"));
    cmd.env_clear()
        .env("LESERPENT_IPC_TOKEN", IPC)
        .env("LESERPENT_REMOTE_TOKEN", TLS)
        .env("LESERPENT_AUTHORITY_WRITER_GENERATION", "unused")
        .arg("--json");
    cmd
}

fn invoke(command: &mut Command, code: i32) -> Value {
    let output = command.output().unwrap();
    let json = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{json} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    for private in [
        ADMIN,
        IPC,
        TLS,
        "only-synthetic-target-may-see",
        "/sys/fs",
        "127.0.0.1",
        "read_id",
        "export_sha256",
        "capture_clock_ms",
        "\"clock\"",
    ] {
        assert!(!json.contains(private));
    }
    serde_json::from_str(&json).unwrap()
}

fn local(issuer: &Daemon, a: &str, b: &str) -> Command {
    let mut cmd = command();
    cmd.arg("--socket")
        .arg(&issuer.socket)
        .args(["evidence", "compare-live", a, b]);
    cmd
}

#[test]
fn one_daemon_pins_both_revisions_over_ipc_and_https_without_files() {
    let a = Target::new(LEFT, Case::Stable);
    let b = Target::new(RIGHT, Case::Large);
    let daemon = Daemon::new(&[("a", &a), ("b", &b)]);
    let ipc = invoke(&mut local(&daemon, "a@1", "b"), 0);
    let tls = invoke(
        command()
            .args(["--remote", &daemon.url, "--remote-ca"])
            .arg(&daemon.ca)
            .args(["evidence", "compare-live", "a", "b@2"]),
        0,
    );
    assert_eq!(ipc, tls);
    assert_eq!(ipc["assessment"], "overlapping_facts");
    assert_eq!(ipc["timeline"]["reported"], "overlap");
    assert_eq!(ipc["timeline"]["aligned"], "unknown_clock");
    assert_eq!(ipc["left"]["session"], "observed");
    assert_eq!(ipc["right"]["binding"]["status"], "consistent");
    assert_eq!(ipc["right"]["binding"]["expected_revision"], "2");
    assert_eq!(ipc["left"]["authority"], ipc["right"]["authority"]);
    assert_eq!((a.count(), b.count()), (10, 10));
    let old = invoke(
        local(&daemon, "a", "b").args(["--since-ms", "1900000000000"]),
        3,
    );
    assert_eq!(old["left"]["capture"]["before_cutoff"], true);
    assert_eq!(old["assessment"], "gaps");
    let same = invoke(&mut local(&daemon, "a", "a"), 3);
    assert_eq!(same["assessment"], "same_runtime");
    assert_eq!(same["timeline"]["aligned"], "not_distinct");
}

#[test]
fn explicit_peer_never_inherits_the_primary_credential_and_same_names_do_not_collide() {
    let a = Target::new(LEFT, Case::Stable);
    let b = Target::new(RIGHT, Case::Stable);
    let east = Daemon::new(&[("dns", &a)]);
    let west = Daemon::new(&[("dns", &b)]);
    let mut cmd = local(&east, "dns", "dns");
    cmd.args(["--peer-remote", &west.url, "--peer-remote-ca"])
        .arg(&west.ca);
    let no_peer = invoke(&mut cmd, 3);
    assert_eq!(no_peer["left"]["session"], "observed");
    assert_eq!(no_peer["right"]["session"], "unavailable");
    let denied = invoke(cmd.env("LESERPENT_PEER_REMOTE_TOKEN", IPC), 3);
    assert_eq!(denied["right"]["session"], "denied");
    assert_eq!(b.count(), 0);
    let report = invoke(cmd.env("LESERPENT_PEER_REMOTE_TOKEN", TLS), 0);
    assert_ne!(report["left"]["authority"], report["right"]["authority"]);
    assert_eq!(report["assessment"], "overlapping_facts");
    let ipc = invoke(
        local(&east, "dns", "dns")
            .arg("--peer-socket")
            .arg(&west.socket)
            .env("LESERPENT_PEER_IPC_TOKEN", IPC),
        0,
    );
    assert_eq!(ipc, report);
}

#[test]
fn mismatched_or_missing_publications_are_gaps_not_an_offline_fallback() {
    let good = Target::new(LEFT, Case::Stable);
    let changed = Target::new(RIGHT, Case::Change);
    let edited = Target::new(RIGHT, Case::Edited);
    let restart = Target::new(RIGHT, Case::Restart);
    let drift = Target::new(RIGHT, Case::CounterDrift);
    let legacy = Target::new(RIGHT, Case::Legacy);
    let denied = Target::new(RIGHT, Case::Denied);
    let d = Daemon::new(&[
        ("good", &good),
        ("change", &changed),
        ("edited", &edited),
        ("restart", &restart),
        ("drift", &drift),
        ("legacy", &legacy),
        ("denied", &denied),
    ]);
    for (runtime, expected) in [
        ("other", "not_registered"),
        ("edited@99", "revision_mismatch"),
        ("change", "generation_mismatch"),
        ("edited", "export_mismatch"),
        ("restart", "run_mismatch"),
        ("drift", "export_mismatch"),
        ("legacy", "unsupported"),
        ("denied", "denied"),
    ] {
        let result = invoke(&mut local(&d, "good", runtime), 3);
        assert_eq!(result["assessment"], "gaps");
        assert_eq!(result["left"]["session"], "observed");
        assert_eq!(result["right"]["session"], expected, "{result}");
        assert!(result["right"]["capture"].is_null() && result["right"]["binding"].is_null());
    }
    assert_eq!((edited.count(), legacy.count(), denied.count()), (5, 2, 1));
    let stable = invoke(&mut local(&d, "good", "change"), 0);
    assert_eq!(stable["right"]["binding"]["generation"], "b".repeat(32));
}

#[test]
fn peer_timeout_preserves_the_available_side_and_recovers_in_place() {
    let a = Target::new(LEFT, Case::Stable);
    let b = Target::new(RIGHT, Case::Unresponsive);
    let east = Daemon::new(&[("dns", &a)]);
    let west = Daemon::new(&[("dns", &b)]);
    let mut compare = local(&east, "dns", "dns");
    compare
        .arg("--peer-socket")
        .arg(&west.socket)
        .env("LESERPENT_PEER_IPC_TOKEN", IPC);
    let timeout = invoke(&mut compare, 3);
    assert_eq!(timeout["assessment"], "gaps");
    assert_eq!(timeout["left"]["session"], "observed");
    assert_eq!(timeout["right"]["session"], "timed_out");
    assert!(timeout["right"]["capture"].is_null() && timeout["right"]["binding"].is_null());
    b.release();
    let resumed = invoke(&mut compare, 0);
    assert_eq!(resumed["left"], timeout["left"]);
    assert_eq!(resumed["right"]["session"], "observed");
    assert_eq!(resumed["assessment"], "overlapping_facts");
}

#[test]
fn disconnect_during_read_preserves_the_other_live_side_and_cannot_rebind_on_restart() {
    let a = Target::new(LEFT, Case::Stable);
    let b = Target::new(RIGHT, Case::Unresponsive);
    let east = Daemon::new(&[("dns", &a)]);
    let west = Daemon::new(&[("dns", &b)]);
    let mut comparison = local(&east, "dns", "dns");
    comparison
        .arg("--peer-socket")
        .arg(&west.socket)
        .env("LESERPENT_PEER_IPC_TOKEN", IPC);
    let task = std::thread::spawn(move || invoke(&mut comparison, 3));
    let deadline = Instant::now() + Duration::from_secs(4);
    while b.count() == 0 {
        assert!(Instant::now() < deadline && !task.is_finished());
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(west);
    b.release();
    let gap = task.join().unwrap();
    assert_eq!(gap["assessment"], "gaps");
    assert_eq!(gap["left"]["session"], "observed");
    assert_eq!(gap["right"]["session"], "unavailable");
    assert!(gap["right"]["capture"].is_null());
    let restarted = Daemon::new(&[("dns", &b)]);
    let recovered = invoke(
        local(&east, "dns", "dns")
            .arg("--peer-socket")
            .arg(&restarted.socket)
            .env("LESERPENT_PEER_IPC_TOKEN", IPC),
        0,
    );
    assert_eq!(recovered["left"], gap["left"]);
    assert_eq!(recovered["right"]["session"], "observed");
}

fn request(cursor: Option<CaptureCursor>) -> RequestEnvelope {
    RequestEnvelope {
        schema_version: PROTOCOL_SCHEMA_VERSION,
        request: ProtocolRequest::CaptureRead(CaptureReadRequest {
            runtime_id: RuntimeId::new("dns").unwrap(),
            principal: Principal {
                id: "operator".into(),
            },
            capabilities: CapabilitySet::new([CAPABILITY_RUNTIME_READ]),
            expected_revision: Some(Revision(1)),
            cursor,
        }),
    }
}

fn error(response: ProtocolResponse) -> String {
    let ProtocolResponse::Error(error) = response else {
        panic!("expected a read error")
    };
    error.code
}

#[test]
fn outstanding_read_is_nonblocking_single_use_and_bound_to_principal_channel_and_registration() {
    let source = Target::new(LEFT, Case::Slow);
    let daemon = Daemon::new(&[("dns", &source)]);
    let send = |r: &RequestEnvelope| send_request(&daemon.socket, IPC, r).unwrap().response;
    let mut denied = request(None);
    let ProtocolRequest::CaptureRead(read) = &mut denied.request else {
        unreachable!()
    };
    read.capabilities = CapabilitySet::new(["runtime.refresh"]);
    assert_eq!(error(send(&denied)), "capture_denied");
    assert_eq!(source.count(), 0);
    let start = || {
        let ProtocolResponse::CaptureRead(read) = send(&request(None)) else {
            panic!("no ticket")
        };
        assert!(read.publication.is_none());
        read.cursor
    };
    let ticket = start();
    let poll = request(Some(ticket.clone()));
    let other_daemon = Daemon::new(&[("dns", &source)]);
    assert_eq!(
        error(
            send_request(&other_daemon.socket, IPC, &poll)
                .unwrap()
                .response
        ),
        "capture_session_changed"
    );
    let mut other = poll.clone();
    let ProtocolRequest::CaptureRead(read) = &mut other.request else {
        unreachable!()
    };
    read.principal.id = "other".into();
    assert_eq!(error(send(&other)), "capture_session_changed");
    let client = HttpsClient::new(&daemon.url, &daemon.ca, TLS.to_owned()).unwrap();
    assert_eq!(
        error(client.send(&poll).unwrap().response),
        "capture_session_changed"
    );
    let ProtocolResponse::CaptureRead(pending) = send(&poll) else {
        panic!("wrong status")
    };
    assert!(pending.publication.is_none());
    assert_eq!(pending.cursor, ticket);
    source.release();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < deadline);
        let ProtocolResponse::CaptureRead(read) = send(&poll) else {
            panic!("lost ticket")
        };
        if read.publication.is_some() {
            let body = serde_json::to_string(&read).unwrap();
            assert!(!body.contains("/sys/fs") && !body.contains("only-synthetic-target-may-see"));
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(error(send(&poll)), "capture_session_changed");
    let replaced = request(Some(start()));
    daemon
        .catalog
        .upsert(
            "dns".into(),
            GewyvernTarget::loopback(source.address, None).unwrap(),
        )
        .unwrap();
    assert_eq!(error(send(&replaced)), "capture_revision_mismatch");
}

#[test]
#[ignore = "requires built leserpentd, sibling leserpent-lese and a desktop session"]
fn built_daemon_cli_and_avalonia_share_the_authorized_read_path() {
    use process::{Process, free_address, start};
    let daemon = std::env::var_os("LESERPENTD_PATH").expect("set LESERPENTD_PATH");
    let app = std::env::var_os("LESERPENT_AVALONIA_PATH").expect("set LESERPENT_AVALONIA_PATH");
    let a = Target::authenticated(LEFT, Case::Stable);
    let b = Target::authenticated(RIGHT, Case::Large);
    let change = Target::authenticated(RIGHT, Case::Change);
    let peer_a = Target::authenticated(RIGHT, Case::Stable);
    let disconnect = Target::authenticated(RIGHT, Case::Unresponsive);
    let dir = fixtures::Temp::new();
    let other = fixtures::Temp::new();
    let peer_token = "test-issuer-peer-222222222222222222222222";
    let primary_addr = free_address();
    let _server = start(
        &daemon,
        &dir,
        TLS,
        &[("a", &a), ("b", &b), ("change", &change)],
        primary_addr,
    );
    let url = format!("https://{primary_addr}");
    let other_addr = free_address();
    let peer_url = format!("https://{other_addr}");
    let peer = start(
        &daemon,
        &other,
        peer_token,
        &[("a", &peer_a), ("disconnect", &disconnect)],
        other_addr,
    );
    let mut peer = Some(peer);
    let rule = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/examples/dns-overlap.lese");
    let cli = invoke(
        command()
            .arg("--socket")
            .arg(dir.0.join("sock"))
            .args(["evidence", "compare-live", "a", "b", "--lese-check"])
            .arg(&rule),
        0,
    );
    assert_eq!(cli["lese_check"]["status"], "passed");
    assert_eq!(change.count(), 0);
    let mut desktop = Command::new(app);
    #[cfg(target_os = "linux")]
    let data_home = dir.0.join("fresh-xdg-data");
    #[cfg(target_os = "linux")]
    desktop.env("XDG_DATA_HOME", &data_home);
    let mut gui = Process(
        desktop
            .env_remove("LESERPENT_DAEMON_PATH")
            .env("LESERPENTD_PATH", &daemon)
            .env("LESERPENT_VERIFY_CAPTURE_TOKEN", TLS)
            .env("LESERPENT_VERIFY_PEER_TOKEN", peer_token)
            .arg("--verify-live-evidence-window")
            .arg(url)
            .arg(dir.0.join("ca"))
            .arg(peer_url)
            .arg(other.0.join("ca"))
            .arg(&rule)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while gui.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "Hub verification timed out");
        if peer.is_some() && disconnect.count() > 0 {
            drop(peer.take());
            disconnect.release();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut stdout = String::new();
    std::io::Read::read_to_string(&mut gui.0.stdout.take().unwrap(), &mut stdout).unwrap();
    assert!(
        gui.0.wait().unwrap().success()
            && stdout.contains("Live comparison: tls=true cached_excluded=true")
    );
    assert!(stdout.contains("peer=true disconnect=true") && peer.is_none());
    for private in [
        ADMIN,
        IPC,
        TLS,
        peer_token,
        "only-synthetic-target-may-see",
        "/sys/fs",
        "read_id",
    ] {
        assert!(!stdout.contains(private));
    }
    assert_eq!((a.count(), b.count(), change.count()), (30, 15, 5));
    assert_eq!((peer_a.count(), disconnect.count()), (5, 1));
    #[cfg(target_os = "linux")]
    assert!(
        !data_home.exists(),
        "read-only comparison created a data directory"
    );
}

fn pair_clients(
    daemon: &std::ffi::OsStr,
    peer_token: &str,
    (east, first): (&fixtures::Temp, std::net::SocketAddr),
    (west, second): (&fixtures::Temp, std::net::SocketAddr),
) -> (Command, pair::PairWindow) {
    remote_pair(
        daemon,
        (east, first, TLS),
        (west, second, peer_token),
        "dns",
    )
}

fn remote_pair(
    daemon: &std::ffi::OsStr,
    (east, first, token): (&fixtures::Temp, std::net::SocketAddr, &str),
    (west, second, peer_token): (&fixtures::Temp, std::net::SocketAddr, &str),
    selector: &str,
) -> (Command, pair::PairWindow) {
    remote_pair_with_review(
        daemon,
        (east, first, token),
        (west, second, peer_token),
        selector,
        std::path::Path::new(""),
    )
}

fn remote_pair_with_review(
    daemon: &std::ffi::OsStr,
    (east, first, token): (&fixtures::Temp, std::net::SocketAddr, &str),
    (west, second, peer_token): (&fixtures::Temp, std::net::SocketAddr, &str),
    selector: &str,
    review: &std::path::Path,
) -> (Command, pair::PairWindow) {
    let app = std::env::var_os("LESERPENT_AVALONIA_PATH").expect("set LESERPENT_AVALONIA_PATH");
    let url = format!("https://{first}");
    let other = format!("https://{second}");
    let ca = east.0.join("ca");
    let peer_ca = west.0.join("ca");
    let window = pair::PairWindow::open(
        Command::new(app)
            .env("LESERPENT_VERIFY_REVIEW_DIR", review)
            .env_remove("LESERPENT_DAEMON_PATH")
            .env("LESERPENTD_PATH", daemon)
            .env("LESERPENT_VERIFY_CAPTURE_TOKEN", token)
            .env("LESERPENT_VERIFY_PEER_TOKEN", peer_token)
            .args(["--verify-live-evidence-pair", &url])
            .arg(&ca)
            .arg(&other)
            .arg(&peer_ca)
            .arg("dns"),
    );
    let mut cli = command();
    cli.env("LESERPENT_REMOTE_TOKEN", token)
        .env("LESERPENT_PEER_REMOTE_TOKEN", peer_token)
        .args(["--remote", &url, "--remote-ca"])
        .arg(&ca)
        .args([
            "evidence",
            "compare-live",
            selector,
            selector,
            "--peer-remote",
            &other,
            "--peer-remote-ca",
        ])
        .arg(&peer_ca);
    (cli, window)
}

#[test]
#[ignore = "requires built leserpentd, a desktop session and natural owner lease expiry"]
fn cli_and_same_hub_window_recover_after_peer_crash_on_the_same_endpoint() {
    use process::{free_address, start};
    let daemon = std::env::var_os("LESERPENTD_PATH").expect("set LESERPENTD_PATH");
    let a = Target::authenticated(LEFT, Case::Stable);
    let b = Target::authenticated(RIGHT, Case::Unresponsive);
    let east = fixtures::Temp::new();
    let west = fixtures::Temp::new();
    let peer_token = "test-issuer-peer-222222222222222222222222";
    let first = free_address();
    let _primary = start(&daemon, &east, TLS, &[("dns", &a)], first);
    let second = free_address();
    let start_peer = || start(&daemon, &west, peer_token, &[("dns", &b)], second);
    let peer = start_peer();
    let (mut cmd, mut window) = pair_clients(&daemon, peer_token, (&east, first), (&west, second));
    let mut check = |code| {
        let cli = invoke(&mut cmd, code);
        assert_eq!(window.read(), cli);
        cli
    };
    let timeout = check(3);
    assert_eq!(timeout["right"]["session"], "timed_out");
    b.release();
    let initial = check(0);
    assert_eq!(timeout["left"], initial["left"]);
    assert_eq!(initial["assessment"], "overlapping_facts");
    assert_ne!(initial["left"]["authority"], initial["right"]["authority"]);
    drop(peer);
    let retry = process::refused_restart(&daemon, &west);
    let gap = check(3);
    assert_eq!(gap["assessment"], "gaps");
    assert_eq!(gap["left"], initial["left"]);
    assert_eq!(gap["right"]["session"], "unavailable");
    assert!(gap["right"]["binding"].is_null() && gap["right"]["capture"].is_null());
    std::thread::sleep(retry.saturating_duration_since(Instant::now()));
    let _recovered = start_peer();
    let resumed = check(0);
    assert_eq!(resumed["left"], initial["left"]);
    assert_eq!(resumed["right"]["session"], "observed");
    assert_ne!(resumed["right"]["authority"], initial["right"]["authority"]);
    assert_eq!(resumed["right"]["binding"], initial["right"]["binding"]);
    assert_eq!(resumed["right"]["capture"], initial["right"]["capture"]);
    window.close();
}
