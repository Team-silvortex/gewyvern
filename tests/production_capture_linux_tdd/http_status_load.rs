//! Closed-loop GETs against one real Caddy. The measured interval excludes
//! attachment, warm-up, socket close, aggregation and report serialization.
use super::*;
use std::sync::mpsc;

#[path = "http_status_stages.rs"]
mod stages;

const SOCKETS: usize = 8;
const WARMUP: usize = 512;
const MEASURED: usize = 32_768;
const SOAK_WINDOWS: usize = 24;
const REQUESTS: usize = SOCKETS * MEASURED;
const MODES: [&str; 4] = ["off", "prefix", "bounded", "rolling"];
// Each mode runs once in each position and follows every other mode once.
const ORDER: [[usize; 4]; 4] = [[0, 1, 3, 2], [1, 2, 0, 3], [2, 3, 1, 0], [3, 0, 2, 1]];
const MIXED: [u16; 8] = [200, 302, 404, 503, 201, 307, 413, 504];
const _: () = assert!(WARMUP.is_multiple_of(MIXED.len()) && MEASURED.is_multiple_of(MIXED.len()));

struct Workload {
    mixed: bool,
    expect_status: bool,
    windows: usize,
}

fn cpu_ns(pid: u32) -> u64 {
    let mut clock = 0;
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock and ts are writable, and each measured process remains
    // alive until the worker finishes. Process clocks include all threads.
    unsafe {
        assert_eq!(libc::clock_getcpuclockid(pid as libc::pid_t, &mut clock), 0);
        assert_eq!(libc::clock_gettime(clock, &mut ts), 0);
    }
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

fn counter(path: &Path, field: &str) -> Option<u64> {
    fs::read_to_string(path).unwrap().lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        if parts.next()? == field {
            parts.next()?.parse().ok()
        } else {
            None
        }
    })
}

// Optional Linux PSI "some" is elapsed time with runnable tasks waiting
// for CPU, not process CPU time or proof of why any request was delayed.
fn pressure_us(path: &Path) -> Option<u64> {
    let data = fs::read_to_string(path).ok()?;
    data.lines()
        .find_map(|line| line.strip_prefix("some "))?
        .split_whitespace()
        .find_map(|field| field.strip_prefix("total="))?
        .parse()
        .ok()
}

fn rss(pid: u32) -> u64 {
    counter(&PathBuf::from(format!("/proc/{pid}/smaps_rollup")), "Rss:").unwrap()
}

fn exchange(stream: &mut TcpStream, (request, prefix): &(String, String)) {
    // Only one outstanding GET. Read the entire fixed Caddy reply without
    // a syscall per header byte or any per-request allocations.
    stream.write_all(request.as_bytes()).unwrap();
    let mut buf = [0u8; 1024];
    let mut used = 0;
    loop {
        let n = stream.read(&mut buf[used..]).unwrap();
        assert_ne!(n, 0, "short or oversized Caddy response");
        used += n;
        let bytes = &buf[..used];
        if let Some(headers) = bytes.strip_suffix(RESPONSE_BODY.as_bytes()) {
            assert!(headers.starts_with(prefix.as_bytes()) && headers.ends_with(b"\r\n\r\n"));
            return;
        }
    }
}

#[test]
#[ignore = "internal, isolated HTTP load client"]
fn client() {
    let (dir, port) = client_scope();
    let windows: usize = std::env::var("GEWY_HTTP_LOAD_WINDOWS")
        .unwrap()
        .parse()
        .unwrap();
    assert!(matches!(windows, 1 | SOAK_WINDOWS));
    let server: u32 = std::env::var("GEWY_HTTP_CADDY_PID")
        .unwrap()
        .parse()
        .unwrap();
    let observer = std::env::var("GEWY_HTTP_CLI_PID")
        .ok()
        .map(|v| v.parse::<u32>().unwrap());
    let stat = PathBuf::from(std::env::var_os("GEWY_HTTP_SCOPE").unwrap()).join("cpu.stat");
    let client_pressure = stat.with_file_name("cpu.pressure");
    let pressure = || {
        [
            pressure_us(Path::new("/proc/pressure/cpu")),
            pressure_us(&client_pressure),
        ]
    };
    let codes = if std::env::var("GEWY_HTTP_LOAD_MIXED").as_deref() == Ok("1") {
        MIXED
    } else {
        [200; MIXED.len()]
    };
    let requests = codes.map(|code| (
        format!("GET /{PATH_MARKER}/{code} HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\n\r\n"),
        format!("HTTP/1.1 {code} "),
    ));
    let cpu = || {
        [
            cpu_ns(std::process::id()),
            cpu_ns(server),
            observer.map_or(0, cpu_ns),
        ]
    };
    let memory = || {
        [
            Some(rss(std::process::id())),
            Some(rss(server)),
            observer.map(rss),
        ]
    };
    let (ready, warm) = mpsc::channel();
    let mut results = vec![vec![0u64; MEASURED]; SOCKETS];
    let mut all = Vec::with_capacity(REQUESTS);
    let mut samples = Vec::with_capacity(windows);
    let mut cookies = Vec::with_capacity(SOCKETS);
    thread::scope(|scope| {
        let mut starts = Vec::new();
        for socket in 0..SOCKETS {
            let (go, wait) = mpsc::channel::<Vec<u64>>();
            let (done, replies) = mpsc::channel();
            starts.push((go, replies));
            let ready = ready.clone();
            let wire = &requests;
            scope.spawn(move || {
                let mut stream = connect(port);
                stream.set_nodelay(true).unwrap();
                // Stagger the cycle across sockets. Both the warm-up and each
                // window end on a complete cycle, with no extra client writes.
                let mut cycle = wire.iter().cycle().skip(socket);
                for _ in 0..WARMUP {
                    exchange(&mut stream, cycle.next().unwrap());
                }
                ready
                    .send(
                        socket2::SockRef::from(&stream)
                            .cookie()
                            .unwrap()
                            .to_string(),
                    )
                    .unwrap();
                drop(ready);
                // A new buffer is also a start signal. Keep sockets open
                // through all CPU/RSS snapshots, including the last one.
                while let Ok(mut latencies) = wait.recv() {
                    for ns in &mut latencies {
                        let request = cycle.next().unwrap();
                        let start = Instant::now();
                        exchange(&mut stream, request);
                        *ns = start.elapsed().as_nanos() as u64;
                    }
                    done.send(latencies).unwrap();
                }
            });
        }
        drop(ready);
        for _ in 0..SOCKETS {
            cookies.push(warm.recv().unwrap());
        }
        for _ in 0..windows {
            let rss_start = memory();
            let throttled = counter(&stat, "nr_throttled");
            let pressure_start = pressure();
            let before = cpu();
            let start = Instant::now();
            for ((gate, _), buffer) in starts.iter().zip(&mut results) {
                gate.send(std::mem::take(buffer)).unwrap();
            }
            for ((_, replies), buffer) in starts.iter().zip(&mut results) {
                *buffer = replies.recv().unwrap();
            }
            let elapsed_ns = start.elapsed().as_nanos() as u64;
            let after = cpu();
            let pressure_end = pressure();
            let periods = counter(&stat, "nr_throttled")
                .zip(throttled)
                .map(|(b, a)| b.checked_sub(a).unwrap());
            let rss_end = memory();
            let mut sample = json!({"elapsed_ns":elapsed_ns,"client_throttled_periods":periods,
            "rps": REQUESTS as u64*1_000_000_000/elapsed_ns});
            for (i, field) in ["host_cpu_some_us", "client_cpu_some_us"]
                .iter()
                .enumerate()
            {
                sample[*field] = json!(
                    pressure_end[i]
                        .zip(pressure_start[i])
                        .and_then(|(end, start)| end.checked_sub(start))
                );
            }
            let mut sum = 0;
            for (i, name) in ["client", "caddy", "cli"].iter().enumerate() {
                if rss_start[i].is_some() {
                    let ns = after[i].checked_sub(before[i]).unwrap();
                    sum += ns;
                    sample[*name] =
                        json!({"cpu_ns":ns,"rss_start_kib":rss_start[i],"rss_end_kib":rss_end[i]});
                }
            }
            sample["cpu_ns_per_request"] = json!(sum / REQUESTS as u64);
            all.clear();
            for buffer in &results {
                all.extend_from_slice(buffer);
            }
            assert_eq!(all.len(), REQUESTS);
            all.sort_unstable();
            for p in [50, 95, 99] {
                sample[format!("p{p}_ns")] = json!(all[(REQUESTS * p).div_ceil(100) - 1]);
            }
            samples.push(sample);
        }
    });
    fs::write(
        dir.join("sample.json"),
        serde_json::to_vec(&json!({"samples":samples,"cookies":cookies})).unwrap(),
    )
    .unwrap();
}

fn verify(mode: &str, exit: i32, report: &Value, cookies: &Value, load: &Workload) -> Value {
    let profiled = matches!(mode, "counts" | "timed");
    let mode = if profiled { "rolling" } else { mode };
    let rows = report["connections"].as_array().unwrap();
    let expected = WARMUP + MEASURED * load.windows;
    assert_eq!(rows.len(), SOCKETS);
    assert!(
        report["counters"]
            .as_object()
            .unwrap()
            .values()
            .all(|n| n == 0)
    );
    let mut coverage = json!({"exit":exit, "outcomes":{}});
    for cookie in cookies.as_array().unwrap() {
        let row = rows.iter().find(|r| r["socket_cookie"] == *cookie).unwrap();
        let outcome = row["outcome"].as_str().unwrap();
        let count = &mut coverage["outcomes"][outcome];
        *count = json!(count.as_u64().unwrap_or(0) + 1);
        match mode {
            "prefix" => assert_eq!(row["status"], 200),
            "bounded" => {
                assert_eq!(
                    row["frame_limit"],
                    json!({"per_direction":8,"request":true,"response":true})
                );
                assert_eq!(row["transactions"].as_array().unwrap().len(), 8);
            }
            "rolling" | "baseline" => {
                assert_eq!(row["first_transaction_index"], expected - 8, "{outcome}");
                assert_eq!(row["transactions"].as_array().unwrap().len(), 8);
                assert!(
                    row["transactions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|tx| tx["status"].is_u64())
                );
            }
            _ => unreachable!(),
        }
    }
    let bounded = mode == "bounded";
    assert_eq!(exit, if bounded { 3 } else { 0 });
    assert_eq!(report["incomplete"], bounded);
    if matches!(mode, "rolling" | "baseline") {
        let life = &report["lifetime_summary"];
        assert_eq!(life["completed_requests"], SOCKETS * expected);
        assert_eq!(
            life["by_method"]["GET"]["completed_requests"],
            SOCKETS * expected
        );
        assert_eq!(
            life["metrics"]["reuse_idle_ns"]["samples"],
            SOCKETS * (expected - 1)
        );
        if !profiled {
            assert_eq!(
                report["timing_summary"]["rolling_window"]["retired_completed_requests"],
                SOCKETS * (expected - 8)
            );
        }
        coverage["lifetime_completions"] = life["completed_requests"].clone();
        if !load.expect_status {
            assert_eq!(mode, "baseline");
            assert!(life.get("by_status").is_none() && life.get("by_status_class").is_none());
        } else if load.mixed {
            assert_eq!(life["by_status"].as_object().unwrap().len(), MIXED.len());
            for code in MIXED {
                assert_eq!(
                    life["by_status"][code.to_string()]["completed_requests"],
                    SOCKETS * expected / MIXED.len()
                );
            }
            let classes = &life["by_status_class"];
            assert_eq!(classes.as_object().unwrap().len(), 4);
            for key in ["2xx", "3xx", "4xx", "5xx"] {
                assert_eq!(classes[key]["completed_requests"], SOCKETS * expected / 4);
                assert_eq!(classes[key]["total_ns"]["samples"], SOCKETS * expected / 4);
            }
            coverage["by_status"] = life["by_status"].clone();
            coverage["class_samples"] = json!(SOCKETS * expected / 4);
        } else {
            assert_eq!(
                life["by_status"]["200"]["completed_requests"],
                SOCKETS * expected
            );
            assert_eq!(
                life["by_status_class"]["2xx"]["total_ns"],
                life["metrics"]["total_ns"]
            );
        }
    }
    if profiled {
        // The lib test worker renders the verified pairs, not a CLI summary.
        coverage["retained_samples"] = json!(SOCKETS * 8);
    } else if mode != "prefix" {
        let summary = &report["timing_summary"];
        assert_eq!(summary["pending_requests"], 0);
        assert_eq!(summary["completed_requests"], SOCKETS * 8);
        coverage["retained_samples"] = summary["completed_requests"].clone();
    }
    coverage
}

fn run(
    product: &CaptureProduct,
    scope: &Scope,
    server: &Process,
    port: u16,
    mode: &str,
    dir: &Path,
    load: Workload,
) -> Value {
    let windows = load.windows;
    fs::create_dir(dir).unwrap();
    detached(scope);
    let flags: &[&str] = match mode {
        "off" | "prefix" | "counts" | "timed" => &[],
        "bounded" => &["--request-timing"],
        "rolling" | "baseline" => &["--request-timing", "--rolling"],
        _ => unreachable!(),
    };
    let start = Instant::now();
    let timeout = if windows == 1 { 90 } else { 240 };
    let capture = match mode {
        "off" => None,
        "counts" | "timed" => Some(stages::start(mode, scope, port, dir)),
        _ => Some(product.start_observer_for(
            "capture-http-status",
            dir,
            scope,
            port,
            flags,
            timeout,
        )),
    };
    let ready_ms = start.elapsed().as_millis();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--ignored",
        "--exact",
        "http_status::packages::load::client",
        "--nocapture",
    ])
    .env("GEWY_HTTP_DIR", dir)
    .env("GEWY_HTTP_SCOPE", &scope.0)
    .env("GEWY_HTTP_PORT", port.to_string())
    .env("GEWY_HTTP_LOAD_WINDOWS", windows.to_string())
    .env("GEWY_HTTP_LOAD_MIXED", if load.mixed { "1" } else { "0" })
    .env("GEWY_HTTP_CADDY_PID", server.0.id().to_string())
    .env_remove("GEWY_HTTP_CLI_PID")
    .stdout(Stdio::null());
    if let Some(cli) = &capture {
        cmd.env("GEWY_HTTP_CLI_PID", cli.0.id().to_string());
    }
    let mut worker = Process(cmd.spawn().unwrap());
    assert!(
        wait(&mut worker, u64::from(timeout) - 15).success(),
        "{mode}"
    );
    let mut data: Value =
        serde_json::from_slice(&fs::read(dir.join("sample.json")).unwrap()).unwrap();
    assert_eq!(data["samples"].as_array().unwrap().len(), windows);
    let mut sample = if windows == 1 {
        data["samples"][0].take()
    } else {
        json!({"windows":data["samples"].take()})
    };
    sample["mode"] = json!(mode);
    if let Some(mut cli) = capture {
        let stop = Instant::now();
        signal(&cli, libc::SIGTERM);
        let exit = wait(&mut cli, 10).code().unwrap();
        sample["stop_ms"] = json!(stop.elapsed().as_millis());
        sample["ready_ms"] = json!(ready_ms);
        detached(scope);
        let report: Value =
            serde_json::from_slice(&fs::read(dir.join("report.json")).unwrap()).unwrap();
        sample["coverage"] = verify(mode, exit, &report, &data["cookies"], &load);
        if matches!(mode, "counts" | "timed") {
            sample["stages"] = stages::checked(mode, &report["profile"]);
        } else {
            assert!(report.get("profile").is_none());
        }
    }
    sample
}

enum Comparison {
    ObserverModes,
    Released,
    BeforeParserChange,
    Stages,
}

fn campaign(comparison: Comparison) {
    let paired = matches!(
        comparison,
        Comparison::Released | Comparison::BeforeParserChange
    );
    let profile_stages = matches!(comparison, Comparison::Stages);
    let exe = std::env::current_exe().unwrap();
    let profile = exe.ancestors().nth(2).and_then(Path::file_name).unwrap();
    assert_eq!(profile, "release", "use cargo test --release");
    let soak_order: &[&str] = if paired {
        match std::env::var("GEWY_HTTP_SOAK_FIRST").as_deref() {
            Ok("rolling") => &["rolling", "baseline"],
            Ok("baseline") | Err(std::env::VarError::NotPresent) => &["baseline", "rolling"],
            _ => panic!("GEWY_HTTP_SOAK_FIRST must be baseline or rolling"),
        }
    } else if profile_stages {
        &[]
    } else {
        &["rolling"]
    };
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_LOAD_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
    let baseline = paired.then(|| {
        let root = PathBuf::from(std::env::var_os("GEWY_HTTP_BASE_ROOT").unwrap());
        let digest = std::env::var("GEWY_HTTP_BASE_SHA256").unwrap();
        assert!(root.is_absolute());
        let dir = out.join("baseline");
        fs::create_dir(&dir).unwrap();
        let base = CaptureProduct::stage_cli(&root, &digest, &dir);
        assert_eq!(command_version(&base.cli, "--version"), "gewyvern 2.8.4");
        assert_ne!(digest, hash(&fs::read(&product.cli).unwrap()));
        base
    });
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let server = caddy(
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
        &out,
        None,
        "load",
    );
    let measure = |mode: &str, dir: &Path, windows| {
        let cli = if mode == "baseline" {
            baseline.as_ref().unwrap()
        } else {
            &product
        };
        run(
            cli,
            &scope,
            &server,
            port,
            mode,
            dir,
            Workload {
                mixed: paired || profile_stages,
                expect_status: mode != "baseline" || !matches!(comparison, Comparison::Released),
                windows,
            },
        )
    };
    // All permutations: each pair occurs in both orders, with and without
    // the unobserved control in between. Use the same Caddy throughout.
    let orders: Vec<Vec<&str>> = if paired || profile_stages {
        let modes = if profile_stages {
            ["rolling", "counts", "timed"]
        } else {
            ["off", "baseline", "rolling"]
        };
        [
            [0, 1, 2],
            [2, 1, 0],
            [1, 2, 0],
            [0, 2, 1],
            [2, 0, 1],
            [1, 0, 2],
        ]
        .map(|row| row.map(|i| modes[i]).to_vec())
        .into()
    } else {
        ORDER.map(|row| row.map(|i| MODES[i]).to_vec()).into()
    };
    let mut rounds = Vec::new();
    for (i, order) in orders.iter().enumerate() {
        let mut samples = Vec::new();
        for &mode in order {
            let sample = measure(mode, &out.join(format!("{i}-{mode}")), 1);
            eprintln!(
                "{} {mode}: {} req/s, {} CPU ns/req, p99 {} ns",
                i + 1,
                sample["rps"],
                sample["cpu_ns_per_request"],
                sample["p99_ns"]
            );
            samples.push(sample);
        }
        rounds.push(samples);
    }
    let mut summary = json!({"schema_version":1,"arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "caddy_version":command_version(Path::new(CADDY),"version"),
        "caddy_sha256":hash(&fs::read(CADDY).unwrap()),
        "product":{"version":product.checked_version(),"cli_sha256":hash(&fs::read(&product.cli).unwrap())},
        "harness_sha256":hash(&fs::read(&exe).unwrap()),
        "profile":profile.to_str().unwrap(),"sockets":SOCKETS,"warmup_per_socket":WARMUP,
        "measured_per_socket":MEASURED, "rounds":rounds});
    if let Some(base) = &baseline {
        summary["baseline"] = json!({"version":command_version(&base.cli, "--version"),
            "cli_sha256":hash(&fs::read(&base.cli).unwrap())});
        summary["statuses"] = json!(MIXED);
        summary["soak_order"] = json!(soak_order);
    }
    if profile_stages {
        summary["statuses"] = json!(MIXED);
        summary["worker_sha256"] = json!(hash(&fs::read(stages::worker()).unwrap()));
    }
    for &mode in soak_order {
        let field = if mode == "baseline" {
            "baseline_soak"
        } else {
            "soak"
        };
        eprintln!("measuring {SOAK_WINDOWS} consecutive windows on {mode}");
        summary[field] = measure(mode, &out.join(field), SOAK_WINDOWS);
    }
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "Linux root/BPF, Caddy, optimized build, new GEWY_HTTP_LOAD_OUT directory"]
fn production_http_load() {
    campaign(Comparison::ObserverModes);
}

#[test]
#[ignore = "Linux root/BPF, Caddy, release build, GEWY_HTTP_LOAD_OUT and pinned 2.8.4 CLI"]
fn production_http_status_load() {
    campaign(Comparison::Released);
}

#[test]
#[ignore = "Linux root/BPF, Caddy, release build, pinned baseline with lifetime status counts"]
fn production_http_parser_load() {
    campaign(Comparison::BeforeParserChange);
}

#[test]
#[ignore = "Linux root/BPF, Caddy, release build, GEWY_HTTP_PROFILE_WORKER lib test executable"]
fn production_http_stage_cost() {
    campaign(Comparison::Stages);
}
