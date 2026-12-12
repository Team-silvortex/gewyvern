//! Closed-loop GETs against one real Caddy. The measured interval excludes
//! attachment, warm-up, socket close, aggregation and report serialization.
use super::*;
use std::sync::mpsc;

const SOCKETS: usize = 8;
const WARMUP: usize = 512;
const MEASURED: usize = 32_768;
const SOAK_WINDOWS: usize = 24;
const REQUESTS: usize = SOCKETS * MEASURED;
const MODES: [&str; 4] = ["off", "prefix", "bounded", "rolling"];
// Each mode runs once in each position and follows every other mode once.
const ORDER: [[usize; 4]; 4] = [[0, 1, 3, 2], [1, 2, 0, 3], [2, 3, 1, 0], [3, 0, 2, 1]];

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

fn rss(pid: u32) -> u64 {
    counter(&PathBuf::from(format!("/proc/{pid}/smaps_rollup")), "Rss:").unwrap()
}

fn exchange(stream: &mut TcpStream, request: &[u8]) {
    // Only one outstanding GET. Read the entire fixed Caddy reply without
    // a syscall per header byte or any per-request allocations.
    stream.write_all(request).unwrap();
    let mut buf = [0u8; 1024];
    let mut used = 0;
    loop {
        let n = stream.read(&mut buf[used..]).unwrap();
        assert_ne!(n, 0, "short or oversized Caddy response");
        used += n;
        let bytes = &buf[..used];
        if let Some(headers) = bytes.strip_suffix(RESPONSE_BODY.as_bytes()) {
            assert!(headers.starts_with(b"HTTP/1.1 200 ") && headers.ends_with(b"\r\n\r\n"));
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
    let request = format!(
        "GET /{PATH_MARKER}/200 HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\n\r\n"
    );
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
        for _ in 0..SOCKETS {
            let (go, wait) = mpsc::channel::<Vec<u64>>();
            let (done, replies) = mpsc::channel();
            starts.push((go, replies));
            let ready = ready.clone();
            let wire = request.as_bytes();
            scope.spawn(move || {
                let mut stream = connect(port);
                stream.set_nodelay(true).unwrap();
                for _ in 0..WARMUP {
                    exchange(&mut stream, wire);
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
                        let start = Instant::now();
                        exchange(&mut stream, wire);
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
            let periods = counter(&stat, "nr_throttled")
                .zip(throttled)
                .map(|(b, a)| b.checked_sub(a).unwrap());
            let rss_end = memory();
            let mut sample = json!({"elapsed_ns":elapsed_ns,"client_throttled_periods":periods,
            "rps": REQUESTS as u64*1_000_000_000/elapsed_ns});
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

fn verify(mode: &str, exit: i32, report: &Value, cookies: &Value, windows: usize) -> Value {
    let rows = report["connections"].as_array().unwrap();
    let expected = WARMUP + MEASURED * windows;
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
            "rolling" => {
                assert_eq!(row["first_transaction_index"], expected - 8, "{outcome}");
                assert_eq!(row["transactions"].as_array().unwrap().len(), 8);
            }
            _ => unreachable!(),
        }
    }
    let bounded = mode == "bounded";
    assert_eq!(exit, if bounded { 3 } else { 0 });
    assert_eq!(report["incomplete"], bounded);
    if mode == "rolling" {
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
        assert_eq!(
            report["timing_summary"]["rolling_window"]["retired_completed_requests"],
            SOCKETS * (expected - 8)
        );
        coverage["lifetime_completions"] = life["completed_requests"].clone();
    }
    if mode != "prefix" {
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
    windows: usize,
) -> Value {
    fs::create_dir(dir).unwrap();
    detached(scope);
    let flags: &[&str] = match mode {
        "off" | "prefix" => &[],
        "bounded" => &["--request-timing"],
        "rolling" => &["--request-timing", "--rolling"],
        _ => unreachable!(),
    };
    let start = Instant::now();
    let timeout = if windows == 1 { 90 } else { 240 };
    let capture = (mode != "off").then(|| {
        product.start_observer_for("capture-http-status", dir, scope, port, flags, timeout)
    });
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
        sample["coverage"] = verify(mode, exit, &report, &data["cookies"], windows);
    }
    sample
}

#[test]
#[ignore = "Linux root/BPF, Caddy, optimized build, new GEWY_HTTP_LOAD_OUT directory"]
fn production_http_load() {
    let exe = std::env::current_exe().unwrap();
    let profile = exe.ancestors().nth(2).and_then(Path::file_name).unwrap();
    assert_eq!(profile, "release", "use cargo test --release");
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_LOAD_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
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
    let mut rounds = Vec::new();
    for (i, order) in ORDER.iter().enumerate() {
        let mut samples = Vec::new();
        for &index in order {
            let mode = MODES[index];
            let sample = run(
                &product,
                &scope,
                &server,
                port,
                mode,
                &out.join(format!("{i}-{mode}")),
                1,
            );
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
    eprintln!("measuring {SOAK_WINDOWS} consecutive windows on one rolling attachment");
    let soak = run(
        &product,
        &scope,
        &server,
        port,
        "rolling",
        &out.join("soak"),
        SOAK_WINDOWS,
    );
    let summary = json!({"schema_version":1,"arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "caddy_version":command_version(Path::new(CADDY),"version"),
        "caddy_sha256":hash(&fs::read(CADDY).unwrap()),
        "product":{"version":product.checked_version(),"cli_sha256":hash(&fs::read(&product.cli).unwrap())},
        "harness_sha256":hash(&fs::read(&exe).unwrap()),
        "profile":profile.to_str().unwrap(),"sockets":SOCKETS,"warmup_per_socket":WARMUP,
        "measured_per_socket":MEASURED, "rounds":rounds, "soak":soak});
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}
