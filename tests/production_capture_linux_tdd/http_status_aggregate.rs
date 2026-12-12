//! Compare a real Caddy cohort with independent client intervals. Upstream
//! barriers use a private Unix socket, never the monitored HTTP connection.
use super::*;
use std::collections::BTreeMap;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};

#[path = "http_status_attribution.rs"]
mod attribution;

const REQUESTS: usize = 8;
const SLOW: usize = 69;
const IDLE: usize = 116;
const METRICS: [&str; 7] = [
    "request_headers_ns",
    "request_body_ns",
    "final_ttfb_ns",
    "response_headers_ns",
    "response_body_ns",
    "total_ns",
    "reuse_idle_ns",
];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Workload {
    Post,
    Mixed,
    BodyControl,
    HeaderControl,
    Attribution,
}

pub(super) fn workload(mode: &str) -> Option<Workload> {
    match mode {
        "timing-aggregate" => Some(Workload::Post),
        "timing-groups" | "timing-continuity" => Some(Workload::Mixed),
        "timing-continuity-body" => Some(Workload::BodyControl),
        "timing-continuity-header" => Some(Workload::HeaderControl),
        "timing-attribution" => Some(Workload::Attribution),
        _ => None,
    }
}

impl Workload {
    fn sockets(self) -> usize {
        match self {
            Self::Post | Self::Attribution => 16,
            Self::Mixed | Self::BodyControl | Self::HeaderControl => 64,
        }
    }

    fn delayed_ack(self, i: usize) -> bool {
        match self {
            Self::BodyControl => i == 19 * REQUESTS,
            Self::HeaderControl => i == 19 * REQUESTS + 1,
            _ => false,
        }
    }

    // Rotate the four method/class pairs across FIFO slots and first requests.
    // Each pair has 100 primary and 28 secondary statuses, not two equal halves.
    fn exchange(self, i: usize) -> (&'static str, u16, u64) {
        if self == Self::Post {
            return ("POST", if i == SLOW { 503 } else { 203 }, 0);
        }
        if self == Self::Attribution {
            let case = attribution::case(i);
            return (case.method, case.status, case.wait_ms);
        }
        let lane = (i + i / REQUESTS) % 4;
        let round = i / 4;
        let method = if lane.is_multiple_of(2) {
            "GET"
        } else {
            "POST"
        };
        let status = match (lane < 2, round < 100) {
            (true, true) => 200,
            (true, false) => 203,
            (false, true) => 503,
            (false, false) => 500,
        };
        let wait = if self.delayed_ack(i) {
            70
        } else if round == 31 + lane * 14 {
            80 + lane * 20
        } else if round == 113 {
            45 + lane * 5
        } else if round == 67 + lane {
            24 + lane * 4
        } else if round.is_multiple_of(10) {
            5 + lane * 2
        } else {
            0
        };
        (method, status, wait as u64)
    }
}

fn address(port: u16) -> SocketAddr {
    SocketAddr::from_abstract_name(format!("gewyvern-timing-{port}")).unwrap()
}

pub(super) fn control(port: u16) -> UnixListener {
    UnixListener::bind_addr(&address(port)).unwrap()
}

fn expect(sync: &mut UnixStream, byte: u8) {
    let mut buf = [0];
    sync.read_exact(&mut buf).unwrap();
    assert_eq!(buf[0], byte);
}

pub(super) fn serve(listener: &TcpListener, control: UnixListener, workload: Workload) {
    control.set_nonblocking(true).unwrap();
    let mut accepted = None;
    until(|| {
        accepted = control.accept().ok();
        accepted.is_some()
    });
    let mut sync = accepted.unwrap().0;
    sync.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    for i in 0..workload.sockets() * REQUESTS {
        let (method, status, _) = workload.exchange(i);
        if workload.delayed_ack(i) {
            let mut local = [0; 2];
            sync.read_exact(&mut local).unwrap();
            continuity::delay_ack(u16::from_be_bytes(local));
            sync.write_all(b"D").unwrap();
        }
        let mut upstream = if method == "POST" {
            chunked::accept_post(listener, false)
        } else {
            let (stream, headers) = chunked::accept_request(listener);
            assert!(headers.starts_with("GET "));
            stream
        };
        sync.write_all(b"Q").unwrap();
        expect(&mut sync, b'H');
        write!(upstream, "HTTP/1.1 {status} Test\r\nX-Lab: {RESPONSE_HEADER}\r\nContent-Length: 9\r\nConnection: close\r\n\r\nabcde").unwrap();
        expect(&mut sync, b'B');
        if workload.delayed_ack(i) {
            continuity::finish_delay();
        }
        upstream.write_all(b"fghi").unwrap();
    }
}

fn pause(i: usize, peak: usize, max_ms: u64) {
    let ms = if i == peak {
        max_ms
    } else if i == peak + 1 {
        28
    } else if (i + peak).is_multiple_of(11) {
        6
    } else {
        0
    };
    thread::sleep(Duration::from_millis(ms));
}

fn measure(
    stream: &mut TcpStream,
    sync: &mut UnixStream,
    i: usize,
    previous: Option<Instant>,
    workload: Workload,
) -> (Value, Instant, u16) {
    let (method, status, wait_ms) = workload.exchange(i);
    let (prefix, suffix) = method.split_at(2);
    let body = if method == "POST" { REQUEST_BODY } else { "" };
    let headers = format!(
        "{suffix} /{PATH_MARKER}/203 HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let quiet = Instant::now();
    if previous.is_some() {
        pause(i, IDLE, 220);
    }
    let start = Instant::now();
    stream.write_all(prefix.as_bytes()).unwrap();
    let started = Instant::now();
    if workload == Workload::Post {
        pause(i, 19, 45);
    }
    let before_headers = Instant::now();
    stream.write_all(headers.as_bytes()).unwrap();
    let after_headers = Instant::now();
    let before_completion = if body.is_empty() {
        before_headers
    } else {
        if workload == Workload::Post {
            pause(i, 37, 50);
        } else if workload == Workload::Attribution {
            thread::sleep(Duration::from_millis(attribution::case(i).upload_ms));
        }
        let before_body = Instant::now();
        stream.write_all(body.as_bytes()).unwrap();
        before_body
    };
    expect(sync, b'Q');
    let uploaded = Instant::now();
    match workload {
        Workload::Post => pause(i, SLOW, 120),
        _ => thread::sleep(Duration::from_millis(wait_ms)),
    }
    let release_headers = Instant::now();
    sync.write_all(b"H").unwrap();
    assert_eq!(stream.peek(&mut [0]).unwrap(), 1);
    let first_reply = Instant::now();
    let header = read_header(stream);
    let received_headers = Instant::now();
    assert!(header.starts_with(&format!("HTTP/1.1 {status} ")));
    assert!(header.contains(RESPONSE_HEADER));
    assert!(
        header
            .lines()
            .any(|h| h.eq_ignore_ascii_case("content-length: 9"))
    );
    let mut prefix = [0; 5];
    stream.read_exact(&mut prefix).unwrap();
    assert_eq!(&prefix, b"abcde");
    let received_prefix = Instant::now();
    if workload == Workload::Post {
        pause(i, 90, 55);
    } else if workload == Workload::Attribution {
        thread::sleep(Duration::from_millis(attribution::case(i).response_ms));
    }
    let release_tail = Instant::now();
    sync.write_all(b"B").unwrap();
    let mut tail = [0; 4];
    stream.read_exact(&mut tail).unwrap();
    let end = Instant::now();
    assert_eq!(&tail, b"fghi");
    let bounds = |min: Duration, max: Duration| [min.as_nanos() as u64, max.as_nanos() as u64];
    // Caddy may deliver the whole header before the client is scheduled.
    // Only the upper bound for its header interval is independently visible.
    let mut sample = json!({
        "request_headers_ns":bounds(before_headers-started, after_headers-start),
        "request_body_ns":if body.is_empty() { [0,0] } else { bounds(before_completion-after_headers, uploaded-before_headers) },
        "final_ttfb_ns":bounds(release_headers-uploaded, first_reply-before_completion),
        "response_headers_ns":bounds(Duration::ZERO, received_headers-release_headers),
        "response_body_ns":bounds(release_tail-received_prefix, end-release_headers),
        "total_ns":bounds(release_tail-started, end-start),
    });
    if let Some(last) = previous {
        sample["reuse_idle_ns"] = json!(bounds(start - quiet, started - last));
    }
    (sample, release_tail, status)
}

pub(super) fn clients(
    port: u16,
    record: impl Fn(&str, &TcpStream, Vec<u16>) -> Value,
    workload: Workload,
) -> Vec<Value> {
    let mut sync = UnixStream::connect_addr(&address(port)).unwrap();
    sync.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut clients = Vec::new();
    for socket in 0..workload.sockets() {
        let mut stream = connect(port);
        stream.set_nodelay(true).unwrap();
        let mut bounds = Vec::new();
        let mut statuses = Vec::new();
        let mut previous = None;
        for index in 0..REQUESTS {
            let i = socket * REQUESTS + index;
            if workload.delayed_ack(i) {
                sync.write_all(&stream.local_addr().unwrap().port().to_be_bytes())
                    .unwrap();
                expect(&mut sync, b'D');
            }
            let (sample, release, status) = measure(&mut stream, &mut sync, i, previous, workload);
            previous = Some(release);
            bounds.push(sample);
            statuses.push(status);
        }
        let mut client = record("aggregate", &stream, statuses);
        client["bounds"] = json!(bounds);
        clients.push(client);
    }
    clients
}

// Independent ascending order statistic: the first rank whose empirical
// cumulative probability reaches the requested percentage.
fn percentile(sorted: &[u64], p: usize) -> Option<u64> {
    sorted
        .iter()
        .enumerate()
        .find(|(i, _)| (i + 1) * 100 >= sorted.len() * p)
        .map(|(_, &ns)| ns)
}

fn duration(tx: &Value, field: &str) -> Option<u64> {
    if field == "total_ns" {
        Some(METRICS[..5].iter().map(|k| tx[k].as_u64().unwrap()).sum())
    } else {
        tx[field].as_u64()
    }
}

fn paths(method: &str, status: u64) -> [String; 6] {
    let class = status / 100;
    let root = format!("/by_method/{method}");
    [
        String::new(),
        format!("/by_status/{status}"),
        format!("/by_status_class/{class}xx"),
        format!("{root}/by_status/{status}"),
        format!("{root}/by_status_class/{class}xx"),
        root,
    ]
}

pub(super) fn check_summary(summary: &Value, report: &Value) {
    let rows = report["connections"].as_array().unwrap();
    let mut outcomes = BTreeMap::new();
    let mut sampled = 0;
    let mut groups = BTreeMap::<String, Vec<_>>::new();
    groups.insert(String::new(), Vec::new());
    let mut pending = 0;
    let mut uploads = 0;
    for row in rows {
        *outcomes
            .entry(row["outcome"].as_str().unwrap())
            .or_insert(0) += 1;
        let transactions = row["transactions"].as_array().unwrap();
        if transactions.iter().any(|tx| !tx["status"].is_null()) {
            sampled += 1;
        }
        uploads += usize::from(row.get("upload_progress").is_some());
        let cookie = row["socket_cookie"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        for (i, tx) in transactions.iter().enumerate() {
            if tx["status"].is_null() {
                pending += 1;
            } else {
                for path in paths(
                    tx["method"].as_str().unwrap(),
                    tx["status"].as_u64().unwrap(),
                ) {
                    groups.entry(path).or_default().push((cookie, i, tx));
                }
            }
        }
    }
    let mut expected = json!({"percentile_method":"nearest_rank", "pending_requests":pending,
        "unfinished_uploads":uploads, "by_method":{}, "by_status":{}, "by_status_class":{}});
    let mut counters = report["counters"].clone();
    counters
        .as_object_mut()
        .unwrap()
        .retain(|_, value| value != 0);
    expected["coverage"] = json!({
        "incomplete":report["incomplete"], "reported_connections":rows.len(),
        "connections_with_samples":sampled, "connections_without_samples":rows.len()-sampled,
        "by_outcome":outcomes, "nonzero_counters":counters
    });
    for (path, complete) in groups {
        let mut group = &mut expected;
        for key in path.split('/').skip(1) {
            group = &mut group[key];
        }
        group["completed_requests"] = json!(complete.len());
        group["metrics"] = expected_metrics(&complete);
        group["phase_attribution"] =
            attribution::expected(&complete, &group["metrics"]["total_ns"]);
    }
    if report["timing_window"]["mode"] == "rolling" {
        let retired: u64 = rows
            .iter()
            .filter_map(|row| row["first_transaction_index"].as_u64())
            .sum();
        expected["rolling_window"] = json!({"sample_scope":"retained_transactions",
            "retired_completed_requests":retired,
            "observed_completed_requests":retired + expected["completed_requests"].as_u64().unwrap()});
    }
    assert_eq!(summary, &expected);
}

fn expected_metrics(complete: &[(u64, usize, &Value)]) -> Value {
    let mut metrics = json!({});
    for field in METRICS {
        let mut values = Vec::new();
        let mut winning = None;
        for &(cookie, i, tx) in complete {
            let Some(ns) = duration(tx, field) else {
                continue;
            };
            values.push(ns);
            if winning.is_none_or(|(n, c, j, _)| ns > n || (ns == n && (cookie, i) < (c, j))) {
                winning = Some((ns, cookie, i, tx));
            }
        }
        values.sort_unstable();
        let slowest = winning.map(|(ns, cookie, index, tx)| {
            json!({
                "duration_ns":ns,"socket_cookie":cookie.to_string(),"transaction_index":index,
                "method":tx["method"],"status":tx["status"]
            })
        });
        metrics[field] = json!({"samples":values.len(), "slowest":slowest,
            "p50_ns":percentile(&values,50),"p95_ns":percentile(&values,95),"p99_ns":percentile(&values,99)});
    }
    metrics
}

#[derive(Default)]
struct ClientGroup {
    ranges: [(Vec<u64>, Vec<u64>); METRICS.len()],
    longest_hold: (u64, usize),
}

pub(super) fn compare(
    scope: &Scope,
    port: u16,
    exit: i32,
    report: &Value,
    mut summary: Value,
    clients: &[Value],
    workload: Workload,
) -> Value {
    let rows = report["connections"].as_array().unwrap();
    assert_eq!(
        exit,
        0,
        "unexpected incomplete capture: {:?}, counters: {}",
        rows.iter()
            .filter(|row| row["outcome"] != "framed")
            .map(|row| (&row["outcome"], &row["sequence_context"]))
            .collect::<Vec<_>>(),
        report["counters"]
    );
    assert_eq!(rows.len(), workload.sockets());
    assert_eq!(clients.len(), workload.sockets());
    assert_eq!(
        report,
        &json!({"schema_version":1,"kind":"http11_request_timing",
        "scope":"ipv4_loopback_client_bidirectional","cgroup":scope.0,"remote_tcp_port":port,
        "incomplete":false,"connections":rows,
        "counters":{"admission_failures":0,"invalid_packets":0,"missing_cookie":0,"unanchored_payload_packets":0}})
    );
    let mut groups = BTreeMap::<String, ClientGroup>::new();
    for (socket, client) in clients.iter().enumerate() {
        let row = rows
            .iter()
            .find(|row| row["socket_cookie"] == client["socket_cookie"])
            .unwrap();
        let transactions = row["transactions"].as_array().unwrap();
        assert_eq!(transactions.len(), REQUESTS);
        assert_eq!(
            row,
            &json!({"socket_cookie":client["socket_cookie"],"local_port":client["local_port"],
            "outcome":"framed","transactions":transactions})
        );
        for (index, tx) in transactions.iter().enumerate() {
            assert_eq!(tx.as_object().unwrap().len(), 9);
            let ordinal = socket * REQUESTS + index;
            let (method, status, hold) = workload.exchange(ordinal);
            assert_eq!(tx["method"], method);
            assert_eq!(tx["interim_statuses"], json!([]));
            assert_eq!(tx["status"], client["client_statuses"][index]);
            let mut intervals = [None; METRICS.len()];
            for (n, field) in METRICS.into_iter().enumerate() {
                let bounds = &client["bounds"][index][field];
                if field == "reuse_idle_ns" && index == 0 {
                    assert!(tx[field].is_null() && bounds.is_null());
                    continue;
                }
                let ns = duration(tx, field).unwrap();
                let min = bounds[0].as_u64().unwrap();
                let max = bounds[1].as_u64().unwrap();
                assert!(
                    (min..=max).contains(&ns),
                    "{field}: {ns} outside {min}..={max}"
                );
                intervals[n] = Some((min, max));
            }
            for path in paths(method, status.into()) {
                let group = groups.entry(path).or_default();
                group.longest_hold = group.longest_hold.max((hold, ordinal));
                for (interval, (low, high)) in intervals.into_iter().zip(&mut group.ranges) {
                    if let Some((min, max)) = interval {
                        low.push(min);
                        high.push(max);
                    }
                }
            }
        }
    }
    let mut totals = json!({});
    for (path, group) in groups {
        let metrics = &mut summary.pointer_mut(&path).unwrap()["metrics"];
        check_bounds(metrics, clients, group, workload, &path);
        if workload == Workload::Mixed {
            totals[if path.is_empty() { "/" } else { &path }] = metrics["total_ns"].take();
        }
    }
    if workload == Workload::Mixed {
        assert_eq!(totals.as_object().unwrap().len(), 21);
        return totals;
    }
    if workload == Workload::Attribution {
        return attribution::compare(&summary, clients);
    }
    for key in [
        "coverage",
        "by_method",
        "by_status",
        "by_status_class",
        "phase_attribution",
    ] {
        summary.as_object_mut().unwrap().remove(key);
    }
    summary
}

fn check_bounds(
    metrics: &mut Value,
    clients: &[Value],
    group: ClientGroup,
    workload: Workload,
    path: &str,
) {
    for (field, (mut low, mut high)) in METRICS.into_iter().zip(group.ranges) {
        low.sort_unstable();
        high.sort_unstable();
        let metric = &mut metrics[field];
        assert_eq!(metric["samples"], low.len(), "{path}/{field}");
        for p in [50, 95, 99] {
            let key = format!("p{p}_ns");
            let min = percentile(&low, p).unwrap();
            let max = percentile(&high, p).unwrap();
            let ns = metric[&key].as_u64().unwrap();
            assert!(
                (min..=max).contains(&ns),
                "{path}/{field}/{key}: {ns} outside {min}..={max}"
            );
            metric["client_bounds_ns"][key] = json!([min, max]);
        }
        // Publish the deterministic client ordinal instead of the socket cookie.
        let slowest = &mut metric["slowest"];
        let cookie = slowest
            .as_object_mut()
            .unwrap()
            .remove("socket_cookie")
            .unwrap();
        let socket = clients
            .iter()
            .position(|c| c["socket_cookie"] == cookie)
            .unwrap();
        let index = slowest["transaction_index"].as_u64().unwrap() as usize;
        let ordinal = socket * REQUESTS + index;
        slowest["socket_index"] = json!(socket);
        slowest["client_bounds_ns"] = clients[socket]["bounds"][index][field].clone();
        match field {
            "total_ns" | "final_ttfb_ns" if workload == Workload::Mixed => {
                assert_eq!(ordinal, group.longest_hold.1, "{path}/{field}");
            }
            "total_ns" | "final_ttfb_ns" if workload == Workload::Post && path.is_empty() => {
                assert_eq!(ordinal, SLOW)
            }
            "reuse_idle_ns" if path.is_empty() => assert_eq!(ordinal, IDLE),
            _ => (),
        }
    }
}
