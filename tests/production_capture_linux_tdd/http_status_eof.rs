//! A close-delimited response needs a server FIN, not just a full header.
use super::*;
use std::net::Shutdown;

const GET: &str = "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n";
const HEAD: &str = "HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n";
const BODY: &str = concat!(
    "HTTP/1.1 204 No Content\r\n\r\n",
    "HTTP/1.1 503 Busy\r\nConnection: close\r\n\r\n",
    "HTTP/1.1 599 private-content-612\r\nContent-Length: 0\r\n\r\n",
);

pub(super) fn caddy_route() -> Value {
    // Ask the HTTP server not to chunk. The independent client still has to
    // verify that neither framing field was actually present on the wire.
    json!({
        "match":[{"path":[format!("/{PATH_MARKER}/502")],"header":{"X-Lab":[REQUEST_HEADER]}}],
        "handle":[{"handler":"static_response","status_code":502,
            "headers":{"X-Lab":[RESPONSE_HEADER],"Connection":["close"],
                "Transfer-Encoding":["identity"]},"body":chunked::body()}],
    })
}

struct Case {
    name: &'static str,
    requests: &'static [&'static str],
    wire: &'static str,
    outcome: &'static str,
    statuses: &'static [u16],
}

// Stream the large controls without allocating an entire payload on either side.
fn extra_body(name: &str) -> impl Iterator<Item = &'static [u8]> {
    const BLOCK: &[u8] = &[b'x'; 16 * 1024];
    let blocks = if matches!(name, "at-limit" | "over-limit") {
        1024
    } else {
        0
    };
    std::iter::repeat_n(BLOCK, blocks).chain((name == "over-limit").then_some(&BLOCK[..1]))
}

fn cases(mode: &str) -> &'static [Case] {
    match mode {
        "eof-caddy" => &[Case {
            name: "caddy",
            requests: &[GET, GET],
            wire: "",
            outcome: "close_delimited",
            statuses: &[200, 502],
        }],
        "eof-fin" => &[
            Case {
                name: "normal",
                requests: &[GET, GET],
                wire: BODY,
                outcome: "close_delimited",
                statuses: &[204, 503],
            },
            Case {
                name: "empty-body",
                requests: &[GET],
                wire: "HTTP/1.1 200 OK\r\n\r\n",
                outcome: "close_delimited",
                statuses: &[200],
            },
            Case {
                name: "implicit",
                requests: &[GET],
                wire: "HTTP/1.1 200 OK\r\n\r\nno length",
                outcome: "close_delimited",
                statuses: &[200],
            },
            Case {
                name: "at-limit",
                requests: &[GET],
                wire: "HTTP/1.1 200 OK\r\n\r\n",
                outcome: "close_delimited",
                statuses: &[200],
            },
        ],
        "eof-reset" => &[Case {
            name: "reset",
            requests: &[GET, GET],
            wire: BODY,
            outcome: "reset_before_eof",
            statuses: &[204],
        }],
        "eof-open" => &[Case {
            name: "client-fin-only",
            requests: &[GET, GET],
            wire: BODY,
            outcome: "awaiting_eof",
            statuses: &[204],
        }],
        "eof-partial" => &[
            Case {
                name: "cut-headers",
                requests: &[GET],
                wire: "HTTP/1.1 200 OK\r\nConnection: close\r\n",
                outcome: "partial_response",
                statuses: &[],
            },
            Case {
                name: "cut-length",
                requests: &[GET],
                wire: "HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\ncut",
                outcome: "partial_response",
                statuses: &[],
            },
            Case {
                name: "missing-zero",
                requests: &[GET],
                wire: "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n",
                outcome: "partial_response",
                statuses: &[],
            },
            Case {
                name: "over-limit",
                requests: &[GET],
                wire: "HTTP/1.1 200 OK\r\n\r\n",
                outcome: "limit_reached",
                statuses: &[],
            },
        ],
        "eof-pipeline" => &[
            Case {
                name: "pending",
                requests: &[GET, GET],
                wire: "HTTP/1.1 200 OK\r\n\r\nbody",
                outcome: "awaiting_final",
                statuses: &[200],
            },
            Case {
                name: "head-first",
                requests: &[HEAD, GET],
                wire: "HTTP/1.1 200 OK\r\n\r\nHTTP/1.1 404 Missing\r\n\r\nbody",
                outcome: "close_delimited",
                statuses: &[200, 404],
            },
        ],
        _ => panic!("unknown close control"),
    }
}

pub(super) fn client_records(
    mode: &str,
    dir: &Path,
    port: u16,
    record: impl Fn(&str, &TcpStream, Vec<u16>) -> Value,
) -> Vec<Value> {
    let mut clients = Vec::new();
    for case in cases(mode) {
        let mut stream = connect(port);
        let start = Instant::now();
        let mut observed = Vec::new();
        if mode == "eof-caddy" {
            for &code in case.statuses {
                write!(stream,"GET /{PATH_MARKER}/{code} HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\n\r\n").unwrap();
                observed.push(read_reply(&mut stream, code, false, dir).0);
            }
        } else {
            stream.write_all(case.requests.concat().as_bytes()).unwrap();
            let mut bytes = vec![0; case.wire.len()];
            stream.read_exact(&mut bytes).unwrap();
            assert!(bytes == case.wire.as_bytes());
            for block in extra_body(case.name) {
                bytes.resize(block.len(), 0);
                stream.read_exact(&mut bytes).unwrap();
                assert!(bytes == block);
            }
            if case.name == "empty-body" {
                timing::wait_for_read_timeout(&mut stream);
                fs::write(dir.join("allow-fin"), []).unwrap();
            }
            match mode {
                "eof-reset" => {
                    fs::write(dir.join("read-before-reset"), []).unwrap();
                    assert_eq!(
                        stream.read(&mut [0]).unwrap_err().kind(),
                        std::io::ErrorKind::ConnectionReset
                    );
                }
                "eof-open" => {
                    stream.shutdown(Shutdown::Write).unwrap();
                    fs::write(dir.join("stop-before-fin"), []).unwrap();
                    // The peer holds this socket until the observer has detached.
                    assert_eq!(stream.read(&mut [0]).unwrap(), 0);
                }
                _ => assert_eq!(stream.read(&mut [0]).unwrap(), 0),
            }
        }
        let mut client = record(case.name, &stream, observed);
        client["elapsed_ns"] = json!(start.elapsed().as_nanos() as u64);
        clients.push(client);
    }
    clients
}

pub(super) fn peer(listener: TcpListener, mode: &str, dir: &Path) -> Option<TcpStream> {
    listener.set_nonblocking(true).unwrap();
    for case in cases(mode) {
        let mut accepted = None;
        until(|| {
            accepted = listener.accept().ok();
            accepted.is_some()
        });
        let mut stream = accepted.unwrap().0;
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let request = case.requests.concat();
        let mut bytes = vec![0; request.len()];
        stream.read_exact(&mut bytes).unwrap();
        assert!(bytes == request.as_bytes());
        stream.write_all(case.wire.as_bytes()).unwrap();
        for block in extra_body(case.name) {
            stream.write_all(block).unwrap();
        }
        if case.name == "empty-body" {
            until(|| dir.join("allow-fin").is_file());
        }
        match mode {
            "eof-reset" => {
                until(|| dir.join("read-before-reset").is_file());
                socket2::SockRef::from(&stream)
                    .set_linger(Some(Duration::ZERO))
                    .unwrap();
            }
            "eof-open" => {
                assert_eq!(stream.read(&mut [0]).unwrap(), 0);
                return Some(stream);
            }
            _ => stream.shutdown(Shutdown::Write).unwrap(),
        }
    }
    None
}

pub(super) fn compare(
    mode: &str,
    scope: &Scope,
    port: u16,
    exit: i32,
    observation: Observation,
    report: &Value,
    clients: &[Value],
) -> Value {
    let (kind, direction) = match observation {
        Observation::Sequence => ("http11_response_sequence", "ipv4_loopback_client_ingress"),
        Observation::Timing => (
            "http11_request_timing",
            "ipv4_loopback_client_bidirectional",
        ),
        Observation::Prefix => unreachable!(),
    };
    let rows = report["connections"].as_array().unwrap();
    let incomplete = !matches!(mode, "eof-caddy" | "eof-fin");
    assert_eq!(exit, if incomplete { 3 } else { 0 }, "{mode}");
    assert_eq!(rows.len(), cases(mode).len());
    assert_eq!(clients.len(), rows.len());
    assert!(
        report
            == &json!({"schema_version":1,"kind":kind,"scope":direction,
        "cgroup":scope.0,"remote_tcp_port":port,"incomplete":incomplete,"connections":rows,
        "counters":{"admission_failures":0,"invalid_packets":0,"missing_cookie":0,"unanchored_payload_packets":0}})
    );
    let mut results = json!({});
    for (case, client) in cases(mode).iter().zip(clients) {
        assert_eq!(client["name"], case.name);
        let row = rows
            .iter()
            .find(|r| r["socket_cookie"] == client["socket_cookie"])
            .unwrap();
        assert_eq!(row["outcome"], case.outcome, "{}", case.name);
        let mut expected = json!({"socket_cookie":client["socket_cookie"],"local_port":client["local_port"],"outcome":case.outcome});
        let mut summary = json!({"outcome":case.outcome,"statuses":case.statuses});
        if let Some(progress) = expected_progress(case.name) {
            expected["body_progress"] = progress.clone();
            summary["body_progress"] = progress;
        }
        if mode == "eof-caddy" {
            assert_eq!(client["client_statuses"], json!(case.statuses));
            summary["client_statuses"] = client["client_statuses"].clone();
        } else {
            let extra = extra_body(case.name).map(<[u8]>::len).sum::<usize>();
            summary["client_bytes"] = json!(case.wire.len() + extra);
        }
        if observation == Observation::Sequence {
            expected["statuses"] = json!(case.statuses);
            let segments = row["server_payload_segments"].as_u64().unwrap();
            assert!(segments > 0);
            expected["server_payload_segments"] = json!(segments);
        } else {
            let tx = row["transactions"].as_array().unwrap();
            assert_eq!(tx.len(), case.requests.len());
            for (i, &request) in case.requests.iter().enumerate() {
                let status = case.statuses.get(i);
                let method = if request == HEAD { "HEAD" } else { "GET" };
                let elapsed = &tx[i]["final_ttfb_ns"];
                if status.is_some() {
                    assert!(elapsed.as_u64().unwrap() <= client["elapsed_ns"].as_u64().unwrap());
                } else {
                    assert!(elapsed.is_null());
                }
                timing::phases::check(&tx[i], client, i, mode == "eof-caddy");
                assert_eq!(tx[i]["method"], method);
                assert_eq!(tx[i]["interim_statuses"], json!([]));
                assert_eq!(tx[i]["status"], json!(status));
            }
            expected["transactions"] = json!(tx);
            let signal = match case.outcome {
                "awaiting_final" | "partial_response" => Some("server_fin"),
                "reset_before_eof" => Some("server_reset"),
                "awaiting_eof" => Some("client_fin_only"),
                _ => None,
            };
            if let Some(signal) = signal {
                expected["pending_signal"] = json!(signal);
                summary["pending_signal"] = json!(signal);
            }
            summary["pending_without_time"] = json!(tx.len() - case.statuses.len());
        }
        assert!(row == &expected, "unexpected fields for {}", case.name);
        results[case.name] = summary;
    }
    json!({"exit":exit,"incomplete":incomplete,"cases":results,"private_fields_absent":true,
        "zero_counters":true,"detached":true})
}

#[test]
#[ignore = "Linux root/BPF, Caddy, new GEWY_HTTP_EOF_OUT directory"]
fn production_http_eof() {
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_EOF_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
    let mut groups = json!({});
    for (key, observation) in [
        ("sequence", Observation::Sequence),
        ("timing", Observation::Timing),
    ] {
        for mode in [
            "eof-caddy",
            "eof-fin",
            "eof-reset",
            "eof-open",
            "eof-partial",
            "eof-pipeline",
        ] {
            if observation == Observation::Sequence && mode == "eof-pipeline" {
                continue;
            }
            groups[key][mode] = run_case(
                &product,
                &scope,
                &out.join(format!("{key}-{mode}")),
                mode,
                observation,
            );
        }
    }
    let summary = json!({"schema_version":1, "arch":std::env::consts::ARCH,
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
