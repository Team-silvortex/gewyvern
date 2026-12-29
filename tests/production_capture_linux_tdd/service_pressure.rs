//! Neither draining a stopped collector nor lowering the offered rate repairs old loss.
use super::*;

#[derive(Clone, Copy)]
struct Load {
    exchanges: u16,
    delay_ms: u64,
    rounds: u32,
    target_per_second: u64,
}

impl Load {
    fn observations(self) -> u64 {
        // Both IPv4 and IPv6, one selected request/reply per iteration.
        4 * u64::from(self.exchanges) * u64::from(self.rounds)
    }
}

const PACED: Load = Load {
    exchanges: 20_000,
    delay_ms: 1,
    rounds: 1,
    target_per_second: 0,
};
const SUSTAINED: Load = Load {
    exchanges: 50_000,
    delay_ms: 0,
    rounds: 24,
    target_per_second: 0,
};
const STEPS: [u64; 5] = [12_000, 16_000, 20_000, 24_000, 12_000];
const BURST: u16 = 4096;

fn pause(collector: &mut Process) {
    signal(collector, libc::SIGSTOP);
    // kill(2) returning does not establish that the collector has stopped.
    let path = format!("/proc/{}/status", collector.0.id());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(collector.0.try_wait().unwrap().is_none());
        if fs::read_to_string(&path).unwrap().lines().any(|line| {
            line.strip_prefix("State:")
                .is_some_and(|s| s.trim_start().starts_with('T'))
        }) {
            return;
        }
        assert!(Instant::now() < deadline, "collector did not stop");
        thread::sleep(Duration::from_millis(2));
    }
}

pub(super) fn settled(directory: &Path, expected: u64) -> CaptureSnapshot {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let s = snapshot(directory);
        assert_eq!(s.state, CaptureState::Running);
        assert!(s.valid_accounting() && s.kernel.matched <= expected);
        if s.kernel.matched == expected && s.reconciles() {
            return s;
        }
        assert!(
            Instant::now() < deadline,
            "expected {expected} events, got {s:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn health(api: SocketAddr, run_id: &str) -> CaptureSnapshot {
    let reply = loopback_api(api, "/health");
    assert_eq!(reply["capture_binding"]["run_id"], run_id);
    let status: CaptureSnapshot = serde_json::from_value(reply["capture"].clone()).unwrap();
    assert_eq!(status.run_id, run_id);
    assert_eq!(status.state, CaptureState::Running);
    assert!(status.valid_accounting());
    status
}

fn check_publication(api: SocketAddr, expected: &CaptureSnapshot) {
    // The status file is committed before the API snapshot changes. At a
    // drained boundary (and only there), wait for the same counters.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let observed = health(api, &expected.run_id);
        if &observed == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "API: {observed:?}, file: {expected:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn cpu_ticks(pid: u32) -> u64 {
    let status = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    // Fields 14 and 15, excluding the possibly space-containing process name.
    let mut fields = status
        .rsplit_once(')')
        .unwrap()
        .1
        .split_ascii_whitespace()
        .skip(11);
    fields.next().unwrap().parse::<u64>().unwrap() + fields.next().unwrap().parse::<u64>().unwrap()
}

fn status_count(status: &str, name: &str) -> u64 {
    status
        .lines()
        .find_map(|line| line.strip_prefix(name))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn process_sample(pid: u32) -> Value {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    json!({
        "rss_kib":status_count(&status, "VmRSS:"),
        "anon_kib":status_count(&status, "RssAnon:"), "vmhwm_kib":status_count(&status, "VmHWM:"),
        "threads":status_count(&status, "Threads:"),
        "file_descriptors":fs::read_dir(format!("/proc/{pid}/fd")).unwrap().count()
    })
}

fn idle_sample(pid: u32, dir: &Path, settled: &CaptureSnapshot, api: Option<SocketAddr>) -> Value {
    let modified = || {
        fs::metadata(dir.join("status.json"))
            .unwrap()
            .modified()
            .unwrap()
    };
    let generation = |addr| {
        let reply = loopback_api(addr, "/health");
        assert_eq!(reply["capture_binding"]["run_id"], settled.run_id);
        reply["capture_binding"]["generation"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let previous = api.map(generation);
    let before = modified();
    thread::sleep(Duration::from_secs(30));
    assert_ne!(modified(), before, "no idle publication");
    assert_eq!(snapshot(dir), *settled);
    let empty = export(dir);
    assert_eq!(empty.capture.as_ref(), Some(settled));
    assert!(empty.facts.is_empty());
    let mut sample = process_sample(pid);
    sample["seconds"] = json!(30);
    if let Some(addr) = api {
        // Probe after sampling so the test connection itself is not a live FD.
        assert_ne!(previous, Some(generation(addr)));
        let view = loopback_api(addr, "/v1/latest/export.json");
        assert_eq!(view["capture"], serde_json::to_value(settled).unwrap());
        assert_eq!(view["facts"], json!([]));
    }
    sample
}

fn measure(
    scope: &Scope,
    peers: &Peers,
    directory: &Path,
    collector: &mut Process,
    load: Load,
    probe: Option<(SocketAddr, &str)>,
) -> Value {
    let period = 4_000_000_000u64
        .checked_div(load.target_per_second)
        .unwrap_or(0);
    let spawn = || {
        paced_worker(
            scope,
            peers,
            load.exchanges,
            load.delay_ms,
            period,
            directory,
        )
    };
    let mut rounds = load.rounds;
    let process = format!("/proc/{}/status", collector.0.id());
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    assert!(hz > 0);
    let cpu_start = cpu_ticks(collector.0.id());
    let started = Instant::now();
    let mut traffic = spawn();
    let mut worker_started = started;
    let mut last_publication = started;
    let mut previous = None;
    let mut intervals = Vec::new();
    let mut rss = Vec::new();
    let mut health_matched = Vec::new();
    loop {
        assert!(collector.0.try_wait().unwrap().is_none());
        let published = fs::metadata(directory.join("status.json"))
            .unwrap()
            .modified()
            .unwrap();
        if previous != Some(published) {
            last_publication = Instant::now();
            if let Some(last) = previous {
                intervals.push(published.duration_since(last).unwrap().as_micros() as u64);
            }
            previous = Some(published);
            let status = fs::read_to_string(&process).unwrap();
            rss.push(status_count(&status, "VmRSS:"));
        }
        if let Some(exit) = traffic.0.try_wait().unwrap() {
            assert!(exit.success());
            if let Some((api, run_id)) = probe {
                // One sample per worker, not one request per event.
                let matched = health(api, run_id).kernel.matched;
                assert!(health_matched.last().is_none_or(|last| matched > *last));
                health_matched.push(matched);
            }
            rounds -= 1;
            if rounds == 0 {
                break;
            }
            worker_started = Instant::now();
            traffic = spawn();
        }
        if started.elapsed() >= Duration::from_secs(240) {
            // A group deadline is not a collector failure. Keep enough
            // context to distinguish a slow sender from a stale publication.
            let current = snapshot(directory);
            let pid = collector.0.id();
            panic!(
                "pressure group timed out: {}",
                json!({
                    "elapsed_ms": started.elapsed().as_millis(),
                    "workers_done": load.rounds - rounds, "workers_total": load.rounds,
                    "current_worker_ms": worker_started.elapsed().as_millis(),
                    "publication_age_ms": last_publication.elapsed().as_millis(),
                    "observed_intervals": intervals.len(),
                    "last_health_matched": health_matched.last(),
                    "latest_matched": current.kernel.matched,
                    "latest_ring_dropped": current.kernel.ring_dropped,
                    "latest_retained": current.retained,
                    "latest_userspace_dropped": current.userspace_dropped,
                    "collector_cpu_ticks": cpu_ticks(pid) - cpu_start,
                    "ticks_per_second": hz, "collector": process_sample(pid)
                })
            );
        }
        thread::sleep(Duration::from_millis(5));
    }
    // The first interval straddles the previous phase (possibly a stopped process).
    assert!(
        intervals.len() > 2,
        "service did not publish while traffic ran"
    );
    json!({"elapsed_ms":started.elapsed().as_millis(),"status_intervals_us":&intervals[1..],
        "expected_observations":load.observations(), "rounds":load.rounds,
        "target_observations_per_second":load.target_per_second,
        "collector_cpu_ticks":cpu_ticks(collector.0.id())-cpu_start, "ticks_per_second":hz,
        "collector_rss_kib":rss, "health_matched":health_matched})
}

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_recovers_after_ring_backpressure() {
    exercise(Pressure::Stopped, 1, None);
}

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_recovers_after_sustained_overload() {
    exercise(Pressure::Running, 1, None);
}

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_api_tracks_overload_and_recovery() {
    exercise(Pressure::Running, 1, Some(api_address()));
}

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_api_repeated_overload_and_idle() {
    exercise(Pressure::Running, 12, Some(api_address()));
}

#[test]
#[ignore = "one hour; requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_api_hour_without_idle() {
    exercise(Pressure::Hour, 1, Some(api_address()));
}

fn api_address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_repeated_overload_and_idle() {
    exercise(Pressure::Running, 12, None);
}

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_pressure_steps() {
    exercise(Pressure::Steps, STEPS.len(), None);
}

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_api_pressure_steps() {
    exercise(Pressure::Steps, STEPS.len(), Some(api_address()));
}

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_PRESSURE_OUT=new-directory"]
fn continuous_cli_api_tight_ring_pressure_steps() {
    // Hold the window budget constant; only reduce headroom during publication.
    exercise_with_ring(Pressure::Steps, STEPS.len(), Some(api_address()), 128);
}

fn measure_hour(
    scope: &Scope,
    peers: &Peers,
    dir: &Path,
    collector: &mut Process,
    api: SocketAddr,
    warm: &CaptureSnapshot,
) -> (Option<Value>, u64) {
    // No settling or idle between groups. Count only the time inside load
    // timers and finish the last worker group even if it crosses one hour.
    let mut chunks = Vec::new();
    let mut elapsed_ms = 0;
    let mut previous = warm.kernel.matched;
    while elapsed_ms < 3_600_000 {
        let mut chunk = measure(
            scope,
            peers,
            dir,
            collector,
            SUSTAINED,
            Some((api, &warm.run_id)),
        );
        let duration = chunk["elapsed_ms"].as_u64().unwrap();
        assert!(duration > 0);
        elapsed_ms += duration;
        let matched = chunk["health_matched"].as_array().unwrap();
        assert_eq!(matched.len(), SUSTAINED.rounds as usize);
        assert!(matched[0].as_u64().unwrap() > previous);
        previous = matched.last().unwrap().as_u64().unwrap();
        // Running status can lag the last worker; do not treat this checkpoint
        // as a drained per-group loss count or compare it to an adjacent API read.
        let checkpoint = snapshot(dir);
        assert_eq!(checkpoint.run_id, warm.run_id);
        assert_eq!(checkpoint.state, CaptureState::Running);
        assert!(checkpoint.valid_accounting());
        chunk["checkpoint"] = json!(checkpoint);
        chunk["process"] = process_sample(collector.0.id());
        chunks.push(chunk);
        eprintln!(
            "Continuous pressure: {elapsed_ms} ms, {} groups",
            chunks.len()
        );
    }
    let observations = SUSTAINED.observations() * chunks.len() as u64;
    (
        Some(json!({"elapsed_ms":elapsed_ms, "chunks":chunks})),
        observations,
    )
}

enum Pressure {
    Stopped,
    Running,
    Hour,
    Steps,
}

fn exercise(mode: Pressure, cycles: usize, api: Option<SocketAddr>) {
    exercise_with_ring(mode, cycles, api, 256);
}

fn exercise_with_ring(mode: Pressure, cycles: usize, api: Option<SocketAddr>, ring_kib: u32) {
    assert_eq!(unsafe { libc::geteuid() }, 0);
    let out = PathBuf::from(std::env::var_os("GEWY_SERVICE_PRESSURE_OUT").expect("new directory"));
    fs::create_dir(&out).unwrap();
    let path = Path::new("/sys/fs/cgroup").join(format!(
        "gewyvern-production-test-pressure-{}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    let scope = Scope(path);
    let peers = peers();
    let dir = out.join("service");
    let ring = ring_kib.to_string();
    let mut args = vec![
        "--serve",
        "--capture-window-ms",
        "200",
        "--capture-ring-kib",
        &ring,
        "--capture-max-facts",
        "4096",
    ];
    let address = api.map(|addr| addr.to_string());
    if let Some(address) = &address {
        args.extend(["--api-socket", address]);
    }
    let mut collector = start(&scope, &peers, &dir, &args);
    ready(&mut collector, &dir);
    let initial = snapshot(&dir);
    let paced = match mode {
        Pressure::Stopped => PACED,
        Pressure::Running | Pressure::Hour | Pressure::Steps => Load {
            exchanges: 2000,
            ..PACED
        },
    };
    let mut results = Vec::with_capacity(cycles);
    let mut last = initial;
    for cycle in 1..=cycles {
        let before = measure(&scope, &peers, &dir, &mut collector, paced, None);
        let warm = settled(&dir, last.kernel.matched + paced.observations());
        assert_recovery(&last, &warm, paced);
        assert_eq!(warm.incomplete, last.incomplete);
        if let Some(api) = api {
            check_publication(api, &warm);
        }
        let (loaded, additional) = match mode {
            Pressure::Stopped => {
                pause(&mut collector);
                let mut burst = worker(&scope, &peers, BURST, 0, &dir);
                assert!(wait(&mut burst, 30).success());
                signal(&collector, libc::SIGCONT);
                (None, 4 * u64::from(BURST))
            }
            Pressure::Hour => {
                measure_hour(&scope, &peers, &dir, &mut collector, api.unwrap(), &warm)
            }
            Pressure::Running | Pressure::Steps => {
                let load = if matches!(mode, Pressure::Steps) {
                    Load {
                        rounds: 4,
                        target_per_second: STEPS[cycle - 1],
                        ..SUSTAINED
                    }
                } else {
                    SUSTAINED
                };
                (
                    Some(measure(
                        &scope,
                        &peers,
                        &dir,
                        &mut collector,
                        load,
                        api.map(|addr| (addr, warm.run_id.as_str())),
                    )),
                    load.observations(),
                )
            }
        };
        let drained = settled(&dir, warm.kernel.matched + additional);
        assert!(drained.retained > warm.retained);
        assert_eq!(drained.incomplete, drained.has_loss());
        if let Some(api) = api {
            check_publication(api, &drained);
        }
        match mode {
            Pressure::Stopped => {
                assert!(drained.kernel.ring_dropped > warm.kernel.ring_dropped);
                assert_eq!(drained.userspace_dropped, warm.userspace_dropped);
            }
            Pressure::Running | Pressure::Hour => assert!(
                drained.userspace_dropped > warm.userspace_dropped,
                "fact limit not exercised in cycle {cycle}"
            ),
            Pressure::Steps => {
                assert!(drained.kernel.ring_dropped >= warm.kernel.ring_dropped);
                assert!(drained.userspace_dropped >= warm.userspace_dropped);
            }
        }

        // Only new exchanges can advance retained after the backlog reconciles.
        let after = measure(&scope, &peers, &dir, &mut collector, paced, None);
        let recovered = settled(&dir, drained.kernel.matched + paced.observations());
        assert_recovery(&drained, &recovered, paced);
        assert_eq!(recovered.incomplete, drained.incomplete);
        if let Some(api) = api {
            check_publication(api, &recovered);
        }
        for s in [&warm, &drained, &recovered] {
            assert_eq!(s.run_id, last.run_id);
            assert!(s.reconciles());
            assert_eq!(s.decode_rejected, 0);
            assert_eq!(
                (s.kernel.malformed, s.kernel.unsupported, s.kernel.no_cookie),
                (0, 0, 0)
            );
        }
        let idle = (matches!(mode, Pressure::Hour)
            || (cycles > 1 && matches!(mode, Pressure::Running)))
        .then(|| idle_sample(collector.0.id(), &dir, &recovered, api));
        results.push(json!({
            "before":before, "warm":warm, "running_load":loaded, "drained":drained,
            "after":after, "recovered":recovered, "idle":idle
        }));
        last = recovered;
        eprintln!("Completed pressure cycle {cycle}/{cycles}");
    }
    signal(&collector, libc::SIGTERM);
    let exit = if last.has_loss() { 3 } else { 0 };
    assert_eq!(wait(&mut collector, 15).code(), Some(exit));
    let terminal = snapshot(&dir);
    assert_eq!(terminal.state, CaptureState::Stopped);
    assert_eq!(terminal.incomplete, last.has_loss());
    assert!(terminal.final_accounted && terminal.valid_accounting());
    assert!(terminal.reconciles());
    assert_eq!(terminal.run_id, last.run_id);
    assert_eq!(terminal.kernel, last.kernel);
    assert_eq!(terminal.retained, last.retained);
    assert_eq!(terminal.userspace_dropped, last.userspace_dropped);
    assert_eq!(terminal.decode_rejected, 0);
    assert_eq!(export(&dir).capture.as_ref(), Some(&terminal));
    if api.is_some() {
        assert_eq!(
            export(&dir.join("state/latest/api/v1/latest"))
                .capture
                .as_ref(),
            Some(&terminal)
        );
    }
    detached(&scope);
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&json!({
            "schema_version":1,"mode":"continuous-cli-pressure","window_ms":200,"ring_kib":ring_kib,"max_facts":4096,
            "cycles":results,"terminal":terminal,"exit_code":exit,"detached":true,"api":api.is_some()
        }))
        .unwrap(),
    )
    .unwrap();
}

fn assert_recovery(previous: &CaptureSnapshot, current: &CaptureSnapshot, paced: Load) {
    assert_eq!(current.retained, previous.retained + paced.observations());
    assert_eq!(current.kernel.ring_dropped, previous.kernel.ring_dropped);
    assert_eq!(current.userspace_dropped, previous.userspace_dropped);
}
