//! Test-only reader for the instrumented form of the rolling maps.
use super::*;
use std::sync::Arc;

#[repr(C)]
#[derive(Default, serde::Serialize)]
struct Stats {
    loop_ns: u64,
    callbacks: u64,
    read_ns: u64,
    refills: u64,
    release_ns: u64,
    releases: u64,
    account_ns: u64,
    accounts: u64,
}

impl Stats {
    fn add(&mut self, next: &Self) {
        self.loop_ns += next.loop_ns;
        self.callbacks += next.callbacks;
        self.read_ns += next.read_ns;
        self.refills += next.refills;
        self.release_ns += next.release_ns;
        self.releases += next.releases;
        self.account_ns += next.account_ns;
        self.accounts += next.accounts;
    }
}

#[repr(C)]
#[derive(Default)]
struct Profiled {
    ring: Ring,
    stats: Stats,
}
const _: () = assert!(size_of::<Profiled>() == 6024);

#[test]
#[ignore = "internal child of the isolated HTTP stage-cost benchmark"]
fn worker() {
    let scope = PathBuf::from(std::env::var_os("GEWY_HTTP_SCOPE").unwrap());
    let dir = PathBuf::from(std::env::var_os("GEWY_HTTP_DIR").unwrap());
    assert_eq!(scope.parent(), Some(Path::new("/sys/fs/cgroup")));
    assert!(
        scope
            .file_name()
            .unwrap()
            .as_encoded_bytes()
            .starts_with(b"gewyvern-production-test-http-packages-")
    );
    assert!(dir.is_absolute());
    let port = std::env::var("GEWY_HTTP_PORT").unwrap().parse().unwrap();
    macro_rules! source {
        ($mode:literal) => {
            concat!(
                "#define HTTP_ROLLING\n#define HTTP_PROFILE ",
                $mode,
                "\n",
                include_str!("../../../../../../ebpf/production/http_timing.bpf.c")
            )
        };
    }
    let spec = timing_spec(match std::env::var("GEWY_HTTP_PROFILE").unwrap().as_str() {
        "counts" => source!("1"),
        "timed" => source!("2"),
        _ => panic!("unexpected profile"),
    });
    let stop = Arc::new(AtomicBool::new(false));
    let sig = signal_hook::flag::register(libc::SIGTERM, Arc::clone(&stop)).unwrap();
    let mut lifetime = Lifetime::default();
    let mut requests = Stats::default();
    let mut responses = Stats::default();
    let extra = tcp_observer::ClientEgress {
        program: c"http_timed_out",
        rows: c"client_flows",
        render_pair: |cookie, s: Option<Profiled>, c: Option<Profiled>, window| {
            let (s, c) = (s.unwrap(), c.unwrap());
            requests.add(&c.stats);
            responses.add(&s.stats);
            render(&mut lifetime, cookie, Some(s.ring), Some(c.ring), window)
        },
    };
    // SAFETY: Both HTTP_PROFILE variants append the same eight u64s to Ring.
    let (mut report, incomplete) = unsafe {
        tcp_observer::observe_scoped(
            spec,
            (&scope, port, 90),
            &stop,
            || eprintln!("HTTP profile ready"),
            |_, _: Profiled| unreachable!("bidirectional capture"),
            Some(extra),
        )
    }
    .unwrap();
    signal_hook::low_level::unregister(sig);
    assert!(!incomplete);
    report["lifetime_summary"] = lifetime.report();
    report["profile"] = json!({"request":requests,"response":responses});
    fs::write(
        dir.join("report.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
}
