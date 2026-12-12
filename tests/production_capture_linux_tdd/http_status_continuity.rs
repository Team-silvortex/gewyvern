//! Repeated mixed Caddy traffic, inside the test's private loopback namespace.
use super::*;
use std::collections::BTreeMap;

pub(super) fn retransmits(stream: &TcpStream) -> u32 {
    use std::os::fd::AsRawFd;
    let mut info = std::mem::MaybeUninit::<libc::tcp_info>::zeroed();
    let mut len = size_of::<libc::tcp_info>() as libc::socklen_t;
    // SAFETY: the kernel is given the exact size of a zeroed TCP_INFO buffer.
    unsafe {
        assert_eq!(
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::IPPROTO_TCP,
                libc::TCP_INFO,
                info.as_mut_ptr().cast(),
                &mut len
            ),
            0
        );
        assert!(len as usize >= std::mem::offset_of!(libc::tcp_info, tcpi_total_retrans) + 4);
        info.assume_init().tcpi_total_retrans
    }
}

fn tc(args: &[&str]) {
    assert!(
        Command::new("tc").args(args).status().unwrap().success(),
        "{args:?}"
    );
}

// Called only from the isolated parent, after the selected client has connected.
pub(super) fn delay_ack(port: u16) {
    tc(&[
        "qdisc", "add", "dev", "lo", "root", "handle", "1:", "prio", "bands", "3", "priomap", "0",
        "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0", "0",
    ]);
    tc(&[
        "qdisc", "add", "dev", "lo", "parent", "1:3", "handle", "30:", "netem", "delay", "40ms",
    ]);
    tc(&[
        "filter",
        "add",
        "dev",
        "lo",
        "parent",
        "1:",
        "protocol",
        "ip",
        "flower",
        "ip_proto",
        "tcp",
        "dst_port",
        &port.to_string(),
        "tcp_flags",
        "0x10/0xff",
        "classid",
        "1:3",
    ]);
}

pub(super) fn finish_delay() {
    let q = Command::new("tc")
        .args(["-j", "-s", "qdisc", "show", "dev", "lo"])
        .output()
        .unwrap();
    assert!(q.status.success());
    let stats: Vec<Value> = serde_json::from_slice(&q.stdout).unwrap();
    let lane = stats.iter().find(|s| s["handle"] == "30:").unwrap();
    assert!(lane["packets"].as_u64().unwrap() > 0);
    assert_eq!(lane["drops"], 0);
    tc(&["qdisc", "del", "dev", "lo", "root"]);
}

pub(super) fn start(dir: &Path, port: u16) -> Process {
    // Ethernet + minimum IPv4 + minimum TCP headers. Never record payload.
    let log = dir.join("trace.log");
    let mut trace = Process(
        Command::new("/usr/bin/tcpdump")
            .env("LC_ALL", "C")
            .args([
                "-i",
                "lo",
                "-nn",
                "--immediate-mode",
                "-s",
                "54",
                "-U",
                "-w",
                "-",
            ])
            .arg(format!("ip and tcp and host 127.0.0.1 and port {port}"))
            .stdout(fs::File::create(dir.join("headers.pcap")).unwrap())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    until(|| {
        let s = fs::read_to_string(&log).unwrap();
        assert!(trace.0.try_wait().unwrap().is_none(), "{s}");
        s.contains("listening on lo")
    });
    trace
}

pub(super) fn stop(dir: &Path, mut trace: Process) {
    signal(&trace, libc::SIGINT);
    assert!(wait(&mut trace, 5).success());
    let log = fs::read_to_string(dir.join("trace.log")).unwrap();
    assert!(
        log.lines().any(|l| l == "0 packets dropped by kernel"),
        "{log}"
    );
}

#[derive(Default)]
struct Direction {
    origin: Option<u32>,
    end: u32,
    close: u8,
    seen: Vec<(u32, u32, u64)>,
    events: Vec<Value>,
}

impl Direction {
    fn accept(&mut self, seq: u32, len: u32, flags: u8, us: u64) {
        if flags & 2 != 0 {
            assert_eq!(len, 0);
            let start = seq.wrapping_add(1);
            assert_eq!(*self.origin.get_or_insert(start), start);
            return;
        }
        let offset = seq.wrapping_sub(self.origin.unwrap());
        if len != 0 || flags & 1 != 0 {
            let delta = i64::from(offset) - i64::from(self.end);
            if delta != 0 || self.close != 0 {
                let previous = self
                    .seen
                    .iter()
                    .find(|&&(at, n, _)| at == offset && n == len);
                let kind = match (self.close, delta, len, previous) {
                    (1, 0, 0, _) if flags == 0x11 => "repeated_empty_fin",
                    (1.., _, _, _) => "after_close",
                    (_, 1.., _, _) => "forward_gap",
                    (_, _, 1.., Some(_)) => "repeated_range",
                    _ => "overlap",
                };
                self.events.push(
                    json!({"kind":kind,"delta_from_expected":delta,"offset":offset,
                    "payload_octets":len, "tcp_flags":flags, "previous_close_flags":self.close,
                    "since_same_range_us":previous.map(|p| us.saturating_sub(p.2))}),
                );
            }
            if len != 0 {
                self.seen.push((offset, len, us));
            }
            self.end = self.end.max(offset.checked_add(len).unwrap());
        }
        if flags & 5 != 0 {
            self.close = flags & 5;
        }
    }
}

// The fixture records classic native-endian pcap, EN10MB, snaplen 54.
// Read only the two IPv4 loopback directions on the selected Caddy port.
fn headers(dir: &Path, port: u16) -> BTreeMap<u16, [Direction; 2]> {
    let data = fs::read(dir.join("headers.pcap")).unwrap();
    let word = |p: &[u8]| u32::from_ne_bytes(p[..4].try_into().unwrap());
    let half = |p: &[u8]| u16::from_be_bytes(p[..2].try_into().unwrap());
    assert_eq!(word(&data), 0xa1b2c3d4);
    assert_eq!(word(&data[16..]), 54);
    assert_eq!(word(&data[20..]), 1);
    let (records, remainder) = data[24..].as_chunks::<70>();
    assert!(remainder.is_empty());
    let log = fs::read_to_string(dir.join("trace.log")).unwrap();
    assert!(
        log.lines()
            .any(|l| l == format!("{} packets captured", records.len()))
    );
    assert!(log.lines().any(|l| l == "0 packets dropped by kernel"));
    let mut flows = BTreeMap::<u16, [Direction; 2]>::new();
    for item in records {
        assert_eq!(word(&item[8..]), 54);
        let us = u64::from(word(item)) * 1_000_000 + u64::from(word(&item[4..]));
        let ip = &item[30..];
        assert_eq!(ip[0], 0x45);
        assert_eq!(ip[9], 6);
        assert_eq!(&ip[12..20], &[127, 0, 0, 1, 127, 0, 0, 1]);
        let tcp = &ip[20..];
        let (src, dst) = (half(tcp), half(&tcp[2..]));
        let (local, side) = if src == port {
            (dst, 1)
        } else {
            assert_eq!(dst, port);
            (src, 0)
        };
        let seq = u32::from_be_bytes(tcp[4..8].try_into().unwrap());
        let len = u32::from(half(&ip[2..])) - 20 - u32::from(tcp[12] >> 4) * 4;
        flows.entry(local).or_default()[side].accept(seq, len, tcp[13], us);
    }
    flows
}

#[test]
#[ignore = "offline: GEWY_HTTP_CONTINUITY_INPUT=completed continuity directory"]
fn replay_http_continuity() {
    let root = PathBuf::from(std::env::var_os("GEWY_HTTP_CONTINUITY_INPUT").unwrap());
    println!("replay: {}", replay(&root));
}

fn replay(root: &Path) -> Value {
    let read = |p: PathBuf| serde_json::from_slice::<Value>(&fs::read(p).unwrap()).unwrap();
    let rounds = read(root.join("rounds.json"));
    let mut anomalies = Vec::new();
    let mut payloads = [0usize; 2];
    for (index, result) in rounds.as_array().unwrap().iter().enumerate() {
        let dir = root.join((index + 1).to_string());
        let clients = read(dir.join("client.json"));
        let report = read(dir.join("report.json"));
        let rows = report["connections"].as_array().unwrap();
        let mut flows = headers(&dir, report["remote_tcp_port"].as_u64().unwrap() as u16);
        assert_eq!(flows.len(), 64);
        assert_eq!(
            *result,
            compare(
                result["exit"].as_i64().unwrap() as i32,
                &report,
                &report["timing_summary"],
                clients.as_array().unwrap()
            )
        );
        for (socket, client) in clients.as_array().unwrap().iter().enumerate() {
            let row = rows
                .iter()
                .find(|r| r["socket_cookie"] == client["socket_cookie"])
                .unwrap();
            let flow = flows
                .remove(&(client["local_port"].as_u64().unwrap() as u16))
                .unwrap();
            for (side, mut stream) in flow.into_iter().enumerate() {
                let direction = ["client", "server"][side];
                let context = &row["sequence_context"][direction];
                let repeats = if side == 0 {
                    row["repeated_request_segments"].as_u64().unwrap_or(0)
                } else {
                    0
                };
                assert!(!stream.seen.is_empty());
                payloads[side] += stream.seen.len();
                for event in &mut stream.events {
                    let start = event
                        .as_object_mut()
                        .unwrap()
                        .remove("offset")
                        .unwrap()
                        .as_u64()
                        .unwrap() as usize;
                    if side == 0 {
                        let mut offset = 0;
                        for slot in 0..8 {
                            let post = (slot + socket) % 2 == 1;
                            let (method, len) = if post {
                                ("POST", REQUEST_BODY.len())
                            } else {
                                ("GET", 0)
                            };
                            offset += format!("{method} /{PATH_MARKER}/203 HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nContent-Length: {len}\r\n\r\n").len();
                            if start < offset + len {
                                event["transaction_index"] = json!(slot);
                                event["whole_body"] = json!(
                                    post && start == offset && event["payload_octets"] == len
                                );
                                break;
                            }
                            offset += len;
                        }
                    }
                }
                if repeats > 0 {
                    assert_eq!(
                        repeats,
                        stream
                            .events
                            .iter()
                            .filter(|e| e["kind"] == "repeated_range")
                            .count() as u64
                    );
                }
                if !stream.events.is_empty() || !context.is_null() {
                    anomalies.push(
                        json!({"round":index+1,"socket_index":socket,"direction":direction,
                        "cli":context,"repeats":repeats,"total_retrans":client["total_retrans"],"trace":stream.events}),
                    );
                }
            }
        }
        assert!(flows.is_empty());
    }
    json!({"rounds":rounds.as_array().unwrap().len(),
        "payload_segments":payloads,"anomalies":anomalies})
}

fn check_trace(audit: &Value, control: &str) {
    for event in audit["anomalies"].as_array().unwrap() {
        let trace = event["trace"].as_array().unwrap();
        if !event["cli"].is_null() {
            let first = trace.first().expect("CLI sequence fault absent from trace");
            for key in [
                "delta_from_expected",
                "payload_octets",
                "tcp_flags",
                "previous_close_flags",
            ] {
                assert_eq!(first[key], event["cli"][key], "{event}");
            }
        } else {
            assert_eq!(event["direction"], "client", "{event}");
            let mut repeats = 0;
            for segment in trace {
                if segment["kind"] == "repeated_empty_fin" {
                    continue;
                }
                assert_eq!(segment["kind"], "repeated_range", "{event}");
                assert_eq!(
                    segment["delta_from_expected"],
                    -segment["payload_octets"].as_i64().unwrap()
                );
                if event["socket_index"] == 19 && !control.is_empty() {
                    assert_eq!(segment["whole_body"], control == "body");
                    assert_eq!(
                        segment["transaction_index"],
                        usize::from(control == "header")
                    );
                }
                repeats += 1;
            }
            assert_eq!(event["repeats"], repeats);
            assert!(event["total_retrans"].as_u64().unwrap() >= repeats as u64);
        }
    }
}

pub(super) fn compare(exit: i32, report: &Value, summary: &Value, clients: &[Value]) -> Value {
    let rows = report["connections"].as_array().unwrap();
    assert_eq!(rows.len(), 64);
    assert_eq!(clients.len(), rows.len());
    assert!(
        report["counters"]
            .as_object()
            .unwrap()
            .values()
            .all(|n| n == 0)
    );
    let mut faults = Vec::new();
    let mut repeats = Vec::new();
    for (index, client) in clients.iter().enumerate() {
        let row = rows
            .iter()
            .find(|r| r["socket_cookie"] == client["socket_cookie"])
            .unwrap();
        assert_eq!(row["local_port"], client["local_port"]);
        let statuses = client["client_statuses"].as_array().unwrap();
        assert_eq!(statuses.len(), 8);
        let txs = row["transactions"].as_array().unwrap();
        if row["outcome"] == "sequence_discontinuity" {
            assert!(txs.is_empty());
            faults.push(json!({"socket_index":index, "context":row["sequence_context"]}));
        } else {
            assert_eq!(row["outcome"], "framed");
            assert_eq!(txs.len(), statuses.len());
            if let Some(count) = row.get("repeated_request_segments") {
                assert!(count.as_u64().unwrap() > 0);
                repeats.push(json!({"socket_index": index, "count":count}));
            }
            for (slot, (tx, status)) in txs.iter().zip(statuses).enumerate() {
                assert_eq!(tx["status"], *status);
                assert_eq!(
                    tx["method"],
                    if (index + slot) % 2 == 1 {
                        "POST"
                    } else {
                        "GET"
                    }
                );
                for key in [
                    "request_headers_ns",
                    "request_body_ns",
                    "final_ttfb_ns",
                    "response_headers_ns",
                    "response_body_ns",
                ] {
                    let bounds = &client["bounds"][slot][key];
                    let range = bounds[0].as_u64().unwrap()..=bounds[1].as_u64().unwrap();
                    assert!(
                        range.contains(&tx[key].as_u64().unwrap()),
                        "{index}/{slot}/{key}"
                    );
                }
            }
        }
    }
    assert_eq!(exit, if faults.is_empty() { 0 } else { 3 });
    assert_eq!(report["incomplete"], !faults.is_empty());
    assert_eq!(summary["completed_requests"], 512 - faults.len() * 8);
    assert_eq!(summary["pending_requests"], 0);
    assert_eq!(summary["unfinished_uploads"], 0);
    let mut result =
        json!({"exit":exit, "completed":summary["completed_requests"],"faults":faults});
    if !repeats.is_empty() {
        result["repeats"] = json!(repeats);
    }
    result
}

#[test]
#[ignore = "Linux root/BPF, Caddy, tcpdump; GEWY_HTTP_CONTINUITY_OUT=new-directory"]
fn production_http_continuity() {
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_CONTINUITY_OUT").unwrap());
    let rounds = std::env::var("GEWY_HTTP_ROUNDS").map_or(24, |n| n.parse::<usize>().unwrap());
    assert!(out.is_absolute() && (1..=100).contains(&rounds));
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
    let mut results = Vec::new();
    let control = std::env::var("GEWY_HTTP_CONTROL").unwrap_or_default();
    let mode = match control.as_str() {
        "" => "timing-continuity",
        "body" => "timing-continuity-body",
        "header" => "timing-continuity-header",
        _ => panic!("unknown control"),
    };
    for n in 1..=rounds {
        let dir = out.join(n.to_string());
        let result = run_case(&product, &scope, &dir, mode, Observation::Timing);
        eprintln!("continuity {n}: {result}");
        results.push(result);
        fs::write(
            out.join("rounds.json"),
            serde_json::to_vec_pretty(&results).unwrap(),
        )
        .unwrap();
    }
    let audit = replay(&out);
    fs::write(
        out.join("trace-summary.json"),
        serde_json::to_vec_pretty(&audit).unwrap(),
    )
    .unwrap();
    check_trace(&audit, &control);
    assert!(
        results.iter().all(|r| match control.as_str() {
            "header" | "body" =>
                r["exit"] == 0
                    && r["repeats"]
                        .as_array()
                        .is_some_and(|items| items.iter().any(|item| item["socket_index"] == 19)),
            _ => r["exit"] == 0,
        }),
        "see rounds.json for incomplete observations"
    );
}
