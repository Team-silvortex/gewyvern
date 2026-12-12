//! Verify the retained suffix against the client's independently read replies.
use super::*;

const fn series<const N: usize>() -> [u16; N] {
    let mut statuses = [200; N];
    let mut i = 0;
    while i < N {
        statuses[i] = [200, 404, 503, 200, 408, 413, 404][i % 7];
        i += 1;
    }
    statuses
}

pub(super) const SEQUENCES: &[Sequence] = &[
    ("exact", &series::<8>()),
    ("one-over", &series::<9>()),
    ("two-over", &series::<10>()),
    ("many-wraps", &series::<257>()),
    ("fresh", &[504]),
];

pub(super) fn handles(mode: &str) -> bool {
    matches!(
        mode,
        "rolling-caddy" | "timing-rolling" | "rolling-lifetime" | "rolling-classes"
    )
}

const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
const MIXED: usize = 112;
const SLOW: usize = 5;
const CODES: [u16; 8] = [200, 302, 404, 503, 201, 307, 413, 504];
const RETIRED: usize = CODES.len() * 51;

// Caddy cannot send the final response before the empty header line.
// The client hold is a lower bound; the full write/read interval is an upper bound.
pub(super) fn mixed_client(stream: &mut TcpStream, dir: &Path, witness: &mut Value, classes: bool) {
    stream.set_nodelay(true).unwrap();
    let mut bounds = Vec::new();
    let count = if classes { RETIRED + 8 } else { MIXED };
    for i in 0..count {
        let method = METHODS[i % METHODS.len()];
        let (code, hold) = if classes {
            // Every non-200 and all four class maxima leave the window.
            let code = if i < RETIRED {
                CODES[i % CODES.len()]
            } else {
                200
            };
            (
                code,
                match i {
                    0..=3 => 100,
                    4..=15 => 28,
                    16..=55 => 9,
                    _ => 2,
                },
            )
        } else {
            (
                if i == SLOW { 503 } else { 200 },
                match i {
                    SLOW => 150,
                    12..=14 => 39,
                    15..=38 => 11,
                    _ => 3,
                },
            )
        };
        let headers = format!(
            "{method} /{PATH_MARKER}/{code} HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nContent-Length: 0\r\n"
        );
        let start = Instant::now();
        stream.write_all(headers.as_bytes()).unwrap();
        let gap = Instant::now();
        thread::sleep(Duration::from_millis(hold));
        let min = gap.elapsed().as_nanos() as u64;
        stream.write_all(b"\r\n").unwrap();
        let actual = read_reply(stream, code, method == "HEAD", dir).0;
        let max = start.elapsed().as_nanos() as u64;
        bounds.push([min, max]);
        witness["client_statuses"]
            .as_array_mut()
            .unwrap()
            .push(json!(actual));
    }
    witness["bounds_ns"] = json!(bounds);
}

fn check_ranges(dist: &Value, bounds: &[[u64; 2]]) {
    assert_eq!(dist["samples"], bounds.len());
    let mut low: Vec<_> = bounds.iter().map(|b| b[0]).collect();
    let mut high: Vec<_> = bounds.iter().map(|b| b[1]).collect();
    low.sort_unstable();
    high.sort_unstable();
    for p in [50, 95, 99] {
        let i = (p * bounds.len()).div_ceil(100) - 1;
        let interval = &dist[format!("p{p}_range_ns")];
        let (a, b) = (interval[0].as_u64().unwrap(), interval[1].as_u64().unwrap());
        assert!(
            a <= b && a <= high[i] && b >= low[i],
            "P{p}: {interval} vs {}..{}",
            low[i],
            high[i]
        );
    }
}

pub(super) fn compare_mixed(
    exit: i32,
    report: &Value,
    lifetime: &Value,
    clients: &[Value],
) -> Value {
    assert_eq!(exit, 0);
    assert_eq!(clients.len(), 1);
    assert_eq!(report["connections"].as_array().unwrap().len(), 1);
    let row = &report["connections"][0];
    let client = &clients[0];
    assert_eq!(row["socket_cookie"], client["socket_cookie"]);
    assert_eq!(row["first_transaction_index"], MIXED - 8);
    let bounds: Vec<[u64; 2]> = serde_json::from_value(client["bounds_ns"].clone()).unwrap();
    assert_eq!(bounds.len(), MIXED);
    assert_eq!(lifetime["metrics"]["reuse_idle_ns"]["samples"], MIXED - 1);
    for name in ["request_headers_ns", "total_ns"] {
        let dist = &lifetime["metrics"][name];
        check_ranges(dist, &bounds);
        let slow = &dist["slowest"];
        assert_eq!(slow["socket_cookie"], row["socket_cookie"]);
        assert_eq!(slow["socket_transaction_index"], SLOW);
        assert_eq!(slow["method"], METHODS[SLOW]);
        assert_eq!(slow["status"], 503);
        assert!(
            (bounds[SLOW][0]..=bounds[SLOW][1]).contains(&slow["duration_ns"].as_u64().unwrap())
        );
    }
    for (i, method) in METHODS.iter().enumerate() {
        let group = &lifetime["by_method"][*method];
        let subset: Vec<_> = bounds
            .iter()
            .skip(i)
            .step_by(METHODS.len())
            .copied()
            .collect();
        assert_eq!(group["completed_requests"], subset.len());
        check_ranges(&group["total_ns"], &subset);
        let slow = &group["total_ns"]["slowest"];
        let at = slow["socket_transaction_index"].as_u64().unwrap() as usize;
        assert_eq!(at % METHODS.len(), i);
        assert_eq!(slow["status"], client["client_statuses"][at]);
        assert!((bounds[at][0]..=bounds[at][1]).contains(&slow["duration_ns"].as_u64().unwrap()));
    }
    json!({"exit":exit,"client_replies":bounds.len(),"first_transaction_index":MIXED-8,
        "methods":METHODS,"per_method":MIXED/METHODS.len(),"retired_slowest":{"index":SLOW,"method":METHODS[SLOW],"status":503},
        "client_percentile_bounds_checked":[50,95,99],"idle_samples":MIXED-1})
}

pub(super) fn compare_classes(
    exit: i32,
    report: &Value,
    summary: &Value,
    lifetime: &Value,
    clients: &[Value],
) -> Value {
    assert_eq!(exit, 0);
    assert_eq!(report["incomplete"], false);
    let [client] = clients else {
        panic!("expected one client")
    };
    let row = &report["connections"][0];
    assert_eq!(report["connections"].as_array().unwrap().len(), 1);
    assert_eq!(row["socket_cookie"], client["socket_cookie"]);
    assert_eq!(row["first_transaction_index"], RETIRED);
    assert_eq!(summary["completed_requests"], 8);
    assert_eq!(summary["by_status"].as_object().unwrap().len(), 1);
    assert_eq!(summary["by_status"]["200"]["completed_requests"], 8);
    let bounds: Vec<[u64; 2]> = serde_json::from_value(client["bounds_ns"].clone()).unwrap();
    let statuses: Vec<u16> = serde_json::from_value(client["client_statuses"].clone()).unwrap();
    assert_eq!(bounds.len(), RETIRED + 8);
    assert_eq!(bounds.len(), statuses.len());
    assert_eq!(lifetime["by_status_class"].as_object().unwrap().len(), 4);
    let mut peaks = json!({});
    for class in 2..=5 {
        let key = format!("{class}xx");
        let group = &lifetime["by_status_class"][&key];
        let subset: Vec<_> = statuses
            .iter()
            .zip(&bounds)
            .filter_map(|(&s, &interval)| (s / 100 == class).then_some(interval))
            .collect();
        assert_eq!(group["completed_requests"], subset.len());
        check_ranges(&group["total_ns"], &subset);
        let peak = &group["total_ns"]["slowest"];
        let at = peak["socket_transaction_index"].as_u64().unwrap() as usize;
        assert_eq!(at, usize::from(class - 2));
        assert_eq!(peak["socket_cookie"], client["socket_cookie"]);
        assert_eq!(peak["status"], statuses[at]);
        assert_eq!(peak["method"], METHODS[at % METHODS.len()]);
        assert!((bounds[at][0]..=bounds[at][1]).contains(&peak["duration_ns"].as_u64().unwrap()));
        peaks[key] = json!(at);
    }
    json!({"exit":exit,"client_replies":bounds.len(),"first_transaction_index":RETIRED,
        "retained_200":8,"by_status":lifetime["by_status"],"retired_peak_indices":peaks,
        "client_percentile_bounds_checked":[50,95,99]})
}

pub(super) fn check_lifetime(mode: &str, lifetime: &Value, summary: &Value, clients: &[Value]) {
    let n = &summary["rolling_window"]["observed_completed_requests"];
    assert_eq!(lifetime["completed_requests"], *n);
    assert_eq!(
        lifetime["percentile_method"],
        "nearest_rank_histogram_inclusive_bounds"
    );
    for (metric, dist) in lifetime["metrics"].as_object().unwrap() {
        if metric != "reuse_idle_ns" {
            assert_eq!(dist["samples"], *n);
        }
    }
    let mut exact = std::collections::BTreeMap::<u16, usize>::new();
    if mode == "timing-rolling" {
        // Exclude 100, 103 and requests without a verified final response.
        exact.extend([(200, 2), (204, 24)]);
    } else {
        for client in clients {
            for code in client["client_statuses"].as_array().unwrap() {
                *exact.entry(code.as_u64().unwrap() as u16).or_default() += 1;
            }
        }
    }
    assert_eq!(
        lifetime["by_status"].as_object().unwrap().len(),
        exact.len()
    );
    for (code, count) in &exact {
        assert_eq!(
            lifetime["by_status"][code.to_string()],
            json!({"completed_requests":count})
        );
    }
    for class in 2..=5 {
        let count: usize = exact
            .range(class * 100..(class + 1) * 100)
            .map(|(_, count)| count)
            .sum();
        let key = format!("{class}xx");
        if count == 0 {
            assert!(lifetime["by_status_class"].get(key).is_none());
        } else {
            let group = &lifetime["by_status_class"][key];
            assert_eq!(group["completed_requests"], count);
            assert_eq!(group["total_ns"]["samples"], count);
        }
    }
    if mode == "rolling-caddy" {
        assert_eq!(n, 285);
        assert_eq!(lifetime["metrics"]["reuse_idle_ns"]["samples"], 280);
        assert_eq!(
            lifetime["by_method"]["POST"]["total_ns"],
            lifetime["metrics"]["total_ns"]
        );
    } else if mode == "timing-rolling" {
        assert_eq!(n, 26);
        assert_eq!(lifetime["by_method"]["HEAD"]["completed_requests"], 1);
        assert_eq!(lifetime["by_method"]["GET"]["completed_requests"], 25);
        assert!(lifetime["by_method"].get("POST").is_none());
        assert_eq!(lifetime["metrics"]["reuse_idle_ns"]["samples"], 0);
    }
}

pub(super) fn compare(exit: i32, report: &Value, summary: &Value, clients: &[Value]) -> Value {
    let rows = report["connections"].as_array().unwrap();
    assert_eq!(exit, 0);
    assert_eq!(report["incomplete"], false);
    assert_eq!(
        report["timing_window"],
        json!({"mode":"rolling","frames_per_direction":8})
    );
    assert_eq!(summary["coverage"]["nonzero_counters"], json!({}));
    assert_eq!(clients.len(), SEQUENCES.len());
    assert_eq!(rows.len(), SEQUENCES.len());
    let mut cases = json!({});
    let mut observed = 0;
    let mut samples = 0;
    for (client, &(name, statuses)) in clients.iter().zip(SEQUENCES) {
        assert_eq!(client["name"], name);
        assert_eq!(client["client_statuses"], json!(statuses));
        let row = rows
            .iter()
            .find(|r| r["socket_cookie"] == client["socket_cookie"])
            .unwrap();
        assert_eq!(row["local_port"], client["local_port"]);
        assert_eq!(row["outcome"], "framed");
        assert!(row.get("frame_limit").is_none());
        let first = statuses.len().saturating_sub(8);
        assert_eq!(row["first_transaction_index"], first);
        let txs = row["transactions"].as_array().unwrap();
        assert_eq!(txs.len(), statuses.len() - first);
        for (i, tx) in txs.iter().enumerate() {
            assert_eq!(tx["method"], "POST");
            assert_eq!(tx["status"], statuses[first + i]);
            assert!(tx["final_ttfb_ns"].is_u64());
            assert_eq!(tx["reuse_idle_ns"].is_u64(), first + i != 0);
        }
        observed += statuses.len();
        samples += txs.len();
        cases[name] = json!({"client_replies":statuses.len(), "first_transaction_index":first,
            "statuses":&statuses[first..]});
    }
    assert_eq!(summary["completed_requests"], samples);
    assert_eq!(summary["pending_requests"], 0);
    assert_eq!(summary["metrics"]["total_ns"]["samples"], samples);
    assert_eq!(summary["metrics"]["reuse_idle_ns"]["samples"], samples - 2);
    assert_eq!(
        summary["rolling_window"],
        json!({"sample_scope":"retained_transactions",
        "observed_completed_requests":observed,"retired_completed_requests":observed-samples})
    );
    json!({"exit":exit,"cases":cases,"window":summary["rolling_window"],
        "timed_samples":samples,"idle_samples":summary["metrics"]["reuse_idle_ns"]["samples"]})
}

#[test]
#[ignore = "Linux root/BPF, fresh GEWY_HTTP_ROLLING_OUT directory"]
fn empty_rolling_capture() {
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_ROLLING_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
    let start = Instant::now();
    let mut cli = Process(
        Command::new(product.cli)
            .args(["capture-http-status", "--capture-cgroup"])
            .arg(&scope.0)
            .args([
                "--request-timing",
                "--rolling",
                "--capture-seconds",
                "1",
                "--capture-tcp-port",
                "8080",
                "--json",
            ])
            .stderr(fs::File::create(out.join("stderr")).unwrap())
            .stdout(fs::File::create(out.join("report.json")).unwrap())
            .spawn()
            .unwrap(),
    );
    let exit = wait(&mut cli, 45);
    eprintln!(
        "one-second empty rolling capture: {exit} in {:?}",
        start.elapsed()
    );
    assert!(exit.success());
    detached(&scope);
    let report: Value =
        serde_json::from_slice(&fs::read(out.join("report.json")).unwrap()).unwrap();
    let life = &report["lifetime_summary"];
    assert_eq!(life["completed_requests"], 0);
    assert_eq!(life["by_method"], json!({}));
    assert_eq!(life["by_status"], json!({}));
    assert_eq!(life["by_status_class"], json!({}));
    for dist in life["metrics"].as_object().unwrap().values() {
        assert_eq!(dist["samples"], 0);
        for field in ["slowest", "p50_range_ns", "p95_range_ns", "p99_range_ns"] {
            assert!(dist[field].is_null());
        }
    }
}

#[test]
#[ignore = "Linux root/BPF, Caddy, new GEWY_HTTP_ROLLING_OUT directory"]
fn production_http_rolling() {
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_ROLLING_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
    let mut groups = json!({});
    for mode in [
        "rolling-caddy",
        "timing-rolling",
        "rolling-lifetime",
        "rolling-classes",
    ] {
        groups[mode] = run_case(&product, &scope, &out.join(mode), mode, Observation::Timing);
    }
    let summary = json!({"schema_version":1,"arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "caddy_version":command_version(Path::new(CADDY),"version"),
        "caddy_sha256":hash(&fs::read(CADDY).unwrap()),
        "product":{"version":product.checked_version(),"cli_sha256":hash(&fs::read(&product.cli).unwrap())},
        "cases":groups});
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}
