use super::http_status::{start_observer, until};
use super::*;
#[path = "memcached_boundaries.rs"]
mod boundaries;
#[path = "memcached_wire.rs"]
mod wire;
const IMAGE: &str =
    "memcached@sha256:084fb554292d1447bc2c68b80c2331b98834514f56c866bc21a61be3c2ee376d";
fn out_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("GEWY_MC_OUT").unwrap())
}
#[test]
#[ignore = "Linux root/BPF and local pinned Memcached image; GEWY_MC_OUT=fresh-directory"]
fn production_cli_memcached() {
    let dir = out_dir();
    fs::create_dir(&dir).unwrap();
    private_peer::run(
        &dir,
        &["--memory=64m", "--pids-limit=32"],
        &[
            IMAGE,
            "memcached",
            "-l",
            "127.0.0.1",
            "-p",
            "11211",
            "-U",
            "0",
            "-B",
            "binary",
            "-t",
            "1",
            "-m",
            "16",
        ],
        &[],
        "GEWY_MC_NET",
        "memcached::isolated",
    );
}
fn connect(port: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    s
}
fn check_net() {
    let expected = PathBuf::from(std::env::var_os("GEWY_MC_NET").unwrap());
    assert_ne!(expected, fs::read_link("/proc/1/ns/net").unwrap());
    assert_eq!(expected, fs::read_link("/proc/self/ns/net").unwrap());
}
#[test]
#[ignore = "internal test peer in owned offline netns"]
fn client() {
    check_net();
    let cg = PathBuf::from(std::env::var_os("GEWY_MC_SCOPE").unwrap());
    assert_eq!(cg.parent(), Some(Path::new("/sys/fs/cgroup")));
    assert!(
        cg.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("gewyvern-production-test-mc-")
    );
    fs::write(cg.join("cgroup.procs"), std::process::id().to_string()).unwrap();
    let dir = PathBuf::from(std::env::var_os("GEWY_MC_DIR").unwrap());
    let case = std::env::var("GEWY_MC_CASE").unwrap();
    let port = std::env::var("GEWY_MC_PORT").unwrap().parse().unwrap();
    let pre = (case == "preexisting").then(|| connect(port));
    fs::write(dir.join("ready"), []).unwrap();
    until(|| dir.join("go").is_file());
    let mut s = pre.unwrap_or_else(|| connect(port));
    if case.starts_with("control-") {
        boundaries::receive(&mut s, &dir, &case);
    } else {
        wire::traffic(&mut s, &case);
    }
}
#[test]
#[ignore = "internal coordinator in owned offline netns"]
fn isolated() {
    check_net();
    until(|| TcpStream::connect(("127.0.0.1", 11211)).is_ok());
    let scope = Scope(PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-mc-{}",
        std::process::id()
    )));
    fs::create_dir(&scope.0).unwrap();
    for case in [
        "quit",
        "quitq",
        "quitq-only",
        "control-quitq-error-split",
        "control-quit-partial",
        "control-quit-body",
        "stat-series",
        "mixed",
        "counters",
        "quiet-counters",
        "quiet-mutations",
        "quiet-concat",
        "keyed-get",
        "touch-expiry",
        "control-gatq-split",
        "control-gatq-partial",
        "control-gat-flags",
        "control-touch-value",
        "control-getk-split",
        "control-getk-short",
        "control-getk-wide",
        "control-getk-no-key",
        "control-getk-miss-shape",
        "control-getk-partial",
        "limit32",
        "overflow33",
        "version",
        "control-unsupported",
        "control-stat-split",
        "control-stat-wrong-id",
        "control-stat-wrong-id-split",
        "control-stat-interrupted",
        "control-stat-no-end",
        "control-stat-bad-end",
        "control-stat-limit",
        "control-stat-at-limit",
        "preexisting",
        "control-split",
        "control-header",
        "control-body",
        "control-flags",
        "control-counter-length",
        "control-counter-extras",
        "control-counter-partial",
        "control-counter-split",
        "control-quiet-counter-split",
        "control-quiet-counter-length",
        "control-quiet-mutation-split",
        "control-quiet-mutation-length",
        "control-quiet-concat-partial",
        "flush",
        "flushq",
        "control-flushq-error-split",
        "control-flush-body",
    ] {
        let dir = out_dir().join(case);
        fs::create_dir(&dir).unwrap();
        let listener = case
            .starts_with("control-")
            .then(|| TcpListener::bind(("127.0.0.1", 0)).unwrap());
        let port = listener
            .as_ref()
            .map_or(11211, |l| l.local_addr().unwrap().port());
        let mut worker = Process(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "memcached::client", "--ignored", "--nocapture"])
                .env("GEWY_MC_SCOPE", &scope.0)
                .env("GEWY_MC_CASE", case)
                .env("GEWY_MC_PORT", port.to_string())
                .env("GEWY_MC_DIR", &dir)
                .spawn()
                .unwrap(),
        );
        until(|| dir.join("ready").is_file());
        let mut capture = start_observer("capture-memcached", &dir, &scope, port);
        if listener.is_none() {
            wire::noop(&mut connect(port));
        } // same service, outside the client cgroup
        fs::write(dir.join("go"), []).unwrap();
        if let Some(l) = listener {
            boundaries::send(l, &dir, case);
        }
        let timeout = if matches!(case, "touch-expiry" | "flush" | "flushq") {
            22
        } else {
            10
        };
        assert!(wait(&mut worker, timeout).success(), "{case}");
        signal(&capture, libc::SIGTERM);
        let status = wait(&mut capture, 10);
        detached(&scope);
        let report = fs::read_to_string(dir.join("report.json")).unwrap();
        if case == "keyed-get" {
            assert!(!report.contains("PRIVATE_GETK_") && !report.contains("gk-empty"));
        }
        if case == "touch-expiry" {
            assert!(!report.contains("PRIVATE_TTL_"));
        }
        let r: Value = serde_json::from_str(&report).unwrap();
        if matches!(case, "stat-series" | "control-stat-split" | "version") {
            for marker in ["curr_connections", "maxconns", "PRIVATE_STAT", "1.6."] {
                assert!(
                    !report.contains(marker),
                    "{case}: unexpected payload in report"
                );
            }
        }
        let complete = matches!(
            case,
            "mixed"
                | "quit"
                | "quitq"
                | "quitq-only"
                | "control-quitq-error-split"
                | "counters"
                | "quiet-counters"
                | "quiet-mutations"
                | "quiet-concat"
                | "keyed-get"
                | "touch-expiry"
                | "version"
                | "stat-series"
                | "control-stat-split"
                | "control-stat-at-limit"
                | "flush"
                | "flushq"
                | "control-flushq-error-split"
                | "control-gatq-split"
                | "control-getk-split"
                | "limit32"
                | "control-split"
                | "control-counter-split"
                | "control-quiet-counter-split"
                | "control-quiet-mutation-split"
        );
        assert_eq!(r["incomplete"], !complete, "{r}");
        assert_eq!(status.code(), Some(if complete { 0 } else { 3 }));
        assert_eq!(
            r["counters"],
            json!({"admission_failures":0,"invalid_packets":0,"missing_cookie":0,"unanchored_payload_packets":u32::from(case=="preexisting")})
        );
        if case == "preexisting" {
            assert_eq!(r["connections"], json!([]));
            continue;
        }
        assert_eq!(r["connections"].as_array().unwrap().len(), 1);
        let row = &r["connections"][0];
        let (outcome, events) = match case {
            "quit" => (
                "framed",
                vec![
                    json!({"operation":"noop","status":0,"result":"ok"}),
                    json!({"operation":"quit","status":0,"result":"ok"}),
                ],
            ),
            "quitq" => (
                "framed",
                vec![json!({"operation":"noop","status":0,"result":"ok"})],
            ),
            "quitq-only" => ("framed", vec![]),
            "control-quitq-error-split" => (
                "framed",
                vec![
                    json!({"operation":"quitq","status":4,"result":"error"}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                ],
            ),
            "control-quit-partial" => ("partial_frame", vec![]),
            "control-quit-body" => ("malformed_frame", vec![]),
            "flush" | "flushq" => ("framed", wire::flush::events(case == "flushq")),
            "control-flushq-error-split" => (
                "framed",
                vec![
                    json!({"operation":"flushq","status":32,"result":"error"}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                ],
            ),
            "control-flush-body" => ("malformed_frame", vec![]),
            "touch-expiry" => ("framed", wire::touch::events()),
            "control-gatq-split" => (
                "framed",
                vec![
                    json!({"operation":"gatq","status":0,"result":"hit","value_bytes":24}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                ],
            ),
            "control-gatq-partial" => ("partial_frame", vec![]),
            "control-touch-value" | "control-gat-flags" => ("malformed_frame", vec![]),
            "keyed-get" => ("framed", wire::keyed_get::events()),
            "control-getk-split" => (
                "framed",
                vec![
                    json!({"operation":"getkq","status":0,"result":"hit","key_bytes":8,"value_bytes":16}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                ],
            ),
            "control-getk-short"
            | "control-getk-wide"
            | "control-getk-no-key"
            | "control-getk-miss-shape" => ("malformed_frame", vec![]),
            "control-getk-partial" => ("partial_frame", vec![]),
            "quiet-concat" => (
                "framed",
                vec![
                    json!({"operation":"set","status":0,"result":"stored"}),
                    json!({"operation":"appendq","status":5,"result":"not_stored"}),
                    json!({"operation":"prependq","status":5,"result":"not_stored"}),
                    json!({"operation":"appendq","status":2,"result":"key_exists"}),
                    json!({"operation":"prependq","status":2,"result":"key_exists"}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                    json!({"operation":"get","status":0,"result":"hit","value_bytes":38}),
                    json!({"operation":"get","status":1,"result":"miss"}),
                ],
            ),
            "quiet-mutations" => (
                "framed",
                vec![
                    json!({"operation":"get","result":"hit","status":0,"value_bytes":3}),
                    json!({"operation":"addq","result":"key_exists","status":2}),
                    json!({"operation":"get","result":"hit","status":0,"value_bytes":6}),
                    json!({"operation":"replaceq","result":"not_found","status":1}),
                    json!({"operation":"deleteq","result":"not_found","status":1}),
                    json!({"operation":"setq","result":"too_large","status":3}),
                    json!({"operation":"noop","result":"ok","status":0}),
                    json!({"operation":"get","result":"hit","status":0,"value_bytes":2}),
                    json!({"operation":"get","result":"miss","status":1}),
                ],
            ),
            "control-quiet-mutation-split" => (
                "framed",
                vec![
                    json!({"operation":"addq","result":"key_exists","status":2}),
                    json!({"operation":"deleteq","result":"deleted","status":0}),
                    json!({"operation":"noop","result":"ok","status":0}),
                ],
            ),
            "quiet-counters" => (
                "framed",
                vec![
                    json!({"operation":"set","status":0,"result":"stored"}),
                    json!({"operation":"set","status":0,"result":"stored"}),
                    json!({"operation":"incrementq","status":1,"result":"not_found"}),
                    json!({"operation":"decrementq","status":6,"result":"non_numeric"}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                    json!({"operation":"get","status":0,"result":"hit","value_bytes":2}),
                ],
            ),
            "control-quiet-counter-split" => (
                "framed",
                vec![
                    json!({"operation":"decrementq","status":6,"result":"non_numeric"}),
                    json!({"operation":"incrementq","status":0,"result":"ok"}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                ],
            ),
            "counters" => {
                let e = |operation, status, result| json!({"operation":operation,"status":status,"result":result});
                (
                    "framed",
                    vec![
                        e("set", 0, "stored"),
                        e("increment", 0, "ok"),
                        e("increment", 0, "ok"),
                        e("decrement", 0, "ok"),
                        e("decrement", 1, "not_found"),
                        e("increment", 6, "non_numeric"),
                        e("noop", 0, "ok"),
                    ],
                )
            }
            "control-counter-split" => (
                "framed",
                vec![
                    json!({"operation":"increment","status":0,"result":"ok"}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                ],
            ),
            "mixed" => {
                assert!(row["server_payload_segments"].as_u64().unwrap() > 1);
                ("framed", wire::expected_mixed())
            }
            "limit32" => (
                "framed",
                vec![json!({"operation":"noop","status":0,"result":"ok"}); 32],
            ),
            "overflow33" => ("limit_reached", vec![]),
            "version" => (
                "framed",
                vec![json!({"operation":"version","status":0,"result":"ok"})],
            ),
            "stat-series" => ("framed", wire::stat::events(&dir)),
            "control-unsupported" => ("unsupported_type", vec![]),
            "control-stat-no-end" => ("partial_frame", vec![]),
            "control-stat-limit" => ("limit_reached", vec![]),
            "control-stat-at-limit" => (
                "framed",
                vec![json!({"operation":"stat","status":0,"result":"complete","entries":4096})],
            ),
            "control-stat-wrong-id-split" => ("malformed_frame", vec![]),
            "control-stat-bad-end" | "control-stat-wrong-id" | "control-stat-interrupted" => {
                ("malformed_frame", vec![])
            }
            "control-stat-split" => (
                "framed",
                vec![
                    json!({"operation":"stat","status":0,"result":"complete","entries":2}),
                    json!({"operation":"noop","status":0,"result":"ok"}),
                ],
            ),
            "control-split" => {
                assert!(row["server_payload_segments"].as_u64().unwrap() >= 5);
                let noop = json!({"operation":"noop","status":0,"result":"ok"});
                (
                    "framed",
                    vec![
                        noop.clone(),
                        json!({"operation":"get","status":0,"result":"hit","value_bytes":24}),
                        noop,
                    ],
                )
            }
            "control-header"
            | "control-body"
            | "control-counter-partial"
            | "control-quiet-concat-partial" => ("partial_frame", vec![]),
            "control-flags"
            | "control-counter-length"
            | "control-counter-extras"
            | "control-quiet-counter-length"
            | "control-quiet-mutation-length" => ("malformed_frame", vec![]),
            _ => unreachable!(),
        };
        assert_eq!(row["outcome"], outcome, "{r}");
        assert_eq!(row["events"], json!(events));
    }
}
