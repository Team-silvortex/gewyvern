//! The two profile modes run an ignored lib test, never a product CLI flag.
use super::*;

pub(super) fn worker() -> PathBuf {
    let path = PathBuf::from(std::env::var_os("GEWY_HTTP_PROFILE_WORKER").unwrap());
    assert!(path.is_absolute());
    path
}

pub(super) fn start(mode: &str, scope: &Scope, port: u16, dir: &Path) -> Process {
    let log = dir.join("stderr");
    let mut proc = Process(
        Command::new(worker())
            .args([
                "--ignored",
                "--exact",
                "--nocapture",
                "live_capture::linux::http_responses::timing::rolling::profile::worker",
            ])
            .env("GEWY_HTTP_SCOPE", &scope.0)
            .env("GEWY_HTTP_PORT", port.to_string())
            .env("GEWY_HTTP_PROFILE", mode)
            .env("GEWY_HTTP_DIR", dir)
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    until(|| {
        let msg = fs::read_to_string(&log).unwrap();
        assert!(proc.0.try_wait().unwrap().is_none(), "{msg}");
        msg.contains("HTTP profile ready")
    });
    proc
}

pub(super) fn checked(mode: &str, stats: &Value) -> Value {
    let mut result = stats.clone();
    let timed = mode == "timed";
    let retired = (SOCKETS * (WARMUP + MEASURED - 8)) as u64;
    let mut releases = 0;
    let mut release_ns = 0;
    // The update timer is recorded once per pair in the request-side map.
    // The triggering direction owns the outer release timer.
    let account_ns = stats["request"]["account_ns"].as_u64().unwrap();
    assert_eq!(stats["request"]["accounts"], retired);
    assert_eq!(stats["response"]["accounts"], 0);
    assert_eq!(stats["response"]["account_ns"], 0);
    let mut parser_ns = 0;
    for side in ["request", "response"] {
        let get = |field: &str| stats[side][field].as_u64().unwrap();
        let read = get("read_ns");
        let release = get("release_ns");
        let rest = get("loop_ns")
            .checked_sub(read)
            .unwrap()
            .checked_sub(release)
            .unwrap();
        assert!(get("callbacks") >= get("refills") && get("refills") > 0);
        assert_eq!(read > 0, timed);
        assert_eq!(rest > 0, timed);
        releases += get("releases");
        release_ns += release;
        parser_ns += rest;
    }
    assert_eq!(releases, retired);
    assert_eq!(account_ns > 0, timed);
    let exclusive = release_ns.checked_sub(account_ns).unwrap();
    assert_eq!(exclusive > 0, timed);
    result["parser_remainder_ns"] = json!(parser_ns);
    result["release_excluding_accounts_ns"] = json!(exclusive);
    result
}
