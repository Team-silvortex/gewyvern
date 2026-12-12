//! Compare package CLIs with a real HTTP/1.1 peer and deterministic FIN/RST controls.
use super::*;
use crate::boundaries::hash;
use std::net::SocketAddrV4;

#[path = "http_status_aggregate.rs"]
mod aggregate;
#[path = "http_status_body.rs"]
mod body;
#[path = "http_status_chunked.rs"]
mod chunked;
#[path = "http_status_continuity.rs"]
mod continuity;
#[path = "http_status_coverage.rs"]
mod coverage;
use body::expected_progress;
#[path = "http_status_eof.rs"]
mod eof;
#[path = "http_status_frame_limit.rs"]
mod frame_limit;
#[path = "http_status_load.rs"]
mod load;
#[path = "http_status_rolling.rs"]
mod rolling;
#[path = "http_status_sequence.rs"]
mod sequence;
#[path = "http_status_timing.rs"]
mod timing;

const CADDY: &str = "/usr/bin/caddy";
const PATH_MARKER: &str = "private-path-471";
const REQUEST_HEADER: &str = "private-client-375";
const REQUEST_BODY: &str = "private-upload-698";
const RESPONSE_HEADER: &str = "private-server-834";
const RESPONSE_BODY: &str = "HTTP/1.1 599 private-content-612";

type Sequence = (&'static str, &'static [u16]);
fn caddy_sequences(mode: &str) -> &'static [Sequence] {
    match mode {
        "caddy" => &[
            ("ok", &[200]),
            ("not-found", &[404]),
            ("unavailable", &[503]),
            ("reuse-ok-first", &[200, 503, 404]),
            ("reuse-error-first", &[503, 200]),
        ],
        "capacity" => sequence::CAPACITY,
        "rolling-caddy" => rolling::SEQUENCES,
        "caddy-chunked" => &[
            ("chunked-first", &[202, 503, 202, 404]),
            ("consecutive", &[200, 202, 202, 503]),
            ("streamed", &[203, 404]),
        ],
        _ => frame_limit::sequences(mode),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    Fin,
    Reset,
}

// Exact bytes independently read before closure. Keep cuts before and after
// the 13-byte boundary in separate runs so their exit codes are observable.
type Response = (&'static str, &'static str, Option<u16>, End);
fn responses(mode: &str) -> &'static [Response] {
    use End::*;
    match mode {
        "prefix" => &[
            ("cut-after-prefix", "HTTP/1.1 502 ", Some(502), Fin),
            ("reset-after-prefix", "HTTP/1.1 502 ", Some(502), Reset),
            (
                "cut-in-body",
                "HTTP/1.1 200 OK\r\nContent-Length: 80\r\n\r\nshort",
                Some(200),
                Fin,
            ),
            (
                "interim",
                "HTTP/1.1 103 Early Hints\r\n\r\nHTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n",
                Some(103),
                Fin,
            ),
        ],
        "incomplete" => &[
            ("empty", "", None, Fin),
            ("cut-before-space", "HTTP/1.1 503", None, Fin),
            ("reset-before-space", "HTTP/1.1 503", None, Reset),
            (
                "fresh-after-eof",
                "HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n",
                Some(201),
                Fin,
            ),
        ],
        _ => sequence::responses(mode),
    }
}

fn caddy(addr: SocketAddrV4, dir: &Path, upstream: Option<&TcpListener>, mode: &str) -> Process {
    let mut routes: Vec<_> = [200, 201, 302, 307, 404, 408, 413, 503, 504].map(|status| json!({
        "match":[{"path":[format!("/{PATH_MARKER}/{status}")],"header":{"X-Lab":[REQUEST_HEADER]}}],
        "handle":[{"handler":"static_response","status_code":status,
            "headers":{"X-Lab":[RESPONSE_HEADER]},"body":RESPONSE_BODY}],
    })).into();
    if mode == "timing-caddy" {
        // One path, different answers: the server must recognize each method.
        for &(method, status) in timing::METHODS {
            routes.push(json!({
                "match":[{"path":[format!("/{PATH_MARKER}/methods")],
                    "method":[method],"header":{"X-Lab":[REQUEST_HEADER]}}],
                "handle":[{"handler":"static_response","status_code":status,
                    "headers":{"X-Lab":[RESPONSE_HEADER]},"body":RESPONSE_BODY}],
            }));
        }
    }
    if mode == "eof-caddy" {
        routes.push(eof::caddy_route());
    }
    if let Some(listener) = upstream {
        routes.push(json!({
            "match":[{"path":[format!("/{PATH_MARKER}/202")],"header":{"X-Lab":[REQUEST_HEADER]}}],
            "handle":[{"handler":"static_response","status_code":202,
                "headers":{"X-Lab":[RESPONSE_HEADER], "Transfer-Encoding":["chunked"]},
                "body":chunked::body()}],
        }));
        routes.push(json!({
            "match":[{"path":[format!("/{PATH_MARKER}/203")],"header":{"X-Lab":[REQUEST_HEADER]}}],
            "handle":[{"handler":"reverse_proxy","flush_interval":"-1ns",
                "upstreams":[{"dial":listener.local_addr().unwrap().to_string()}]}],
        }));
    }
    let config = json!({"admin":{"disabled":true,"config":{"persist":false}},
        "apps":{"http":{"servers":{"lab":{"listen":[addr.to_string()],
            "automatic_https":{"disable":true},"routes":routes}}}}});
    let mut server = Process(
        Command::new("/usr/bin/setpriv")
            .args([
                "--reuid=65534",
                "--regid=65534",
                "--clear-groups",
                "--no-new-privs",
                CADDY,
                "run",
                "--config",
                "-",
            ])
            .env_clear()
            .current_dir("/tmp")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(fs::File::create(dir.join("server.log")).unwrap())
            .spawn()
            .unwrap(),
    );
    serde_json::to_writer(server.0.stdin.take().unwrap(), &config).unwrap();
    until(|| {
        assert!(
            server.0.try_wait().unwrap().is_none(),
            "Caddy startup failed"
        );
        TcpStream::connect(addr).is_ok()
    });
    server
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    stream
}

fn read_response(stream: &mut TcpStream, status: u16, last: bool, dir: &Path) -> (u16, usize) {
    let connection = if last { "close" } else { "keep-alive" };
    // Don't let formatting issue separate writes for headers and body. A
    // static close response can otherwise race the final request bytes.
    let request = format!(
        "POST /{PATH_MARKER}/{status} HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nContent-Length: {}\r\nConnection: {connection}\r\n\r\n{REQUEST_BODY}",
        REQUEST_BODY.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    read_reply(stream, status, false, dir)
}

fn read_header(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    while !buf.ends_with(b"\r\n\r\n") {
        assert!(buf.len() < 8192);
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        buf.push(byte[0]);
    }
    String::from_utf8(buf).unwrap()
}

fn read_reply(stream: &mut TcpStream, status: u16, head: bool, dir: &Path) -> (u16, usize) {
    let header = read_header(stream);
    assert!(header.starts_with("HTTP/1.1 "));
    let actual = header[9..12].parse::<u16>().unwrap();
    assert_eq!(actual, status);
    let field = |name: &str| {
        header.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    assert!(field("x-lab") == Some(RESPONSE_HEADER));
    if actual == 502 {
        assert!(field("content-length").is_none());
        assert!(field("transfer-encoding").is_none());
        let expected = chunked::body();
        let mut bytes = vec![0; expected.len()];
        stream.read_exact(&mut bytes).unwrap();
        assert!(bytes == expected.as_bytes());
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        return (actual, 0);
    }
    if matches!(actual, 202 | 203) {
        assert!(field("content-length").is_none());
        assert!(field("transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked")));
        return (
            actual,
            chunked::read_body(stream, (actual == 203).then_some(dir)),
        );
    }
    assert!(field("transfer-encoding").is_none());
    assert_eq!(
        field("content-length").unwrap().parse::<usize>().unwrap(),
        RESPONSE_BODY.len()
    );
    if !head {
        let mut body = [0; RESPONSE_BODY.len()];
        stream.read_exact(&mut body).unwrap();
        assert!(body == RESPONSE_BODY.as_bytes());
    }
    (actual, 0)
}

#[test]
#[ignore = "internal scoped HTTP client"]
fn client() {
    let (dir, port) = client_scope();
    let mode = std::env::var("GEWY_HTTP_MODE").unwrap();
    let mut records = Vec::new();
    let record = |name: &str, stream: &TcpStream, statuses: Vec<u16>| {
        let mut record = json!({
            "name":name,"client_statuses":statuses,"local_port":stream.local_addr().unwrap().port(),
            "socket_cookie":socket2::SockRef::from(stream).cookie().unwrap().to_string(),
        });
        if mode.starts_with("timing-continuity") {
            record["total_retrans"] = json!(continuity::retransmits(stream));
        }
        record
    };
    let sequences = caddy_sequences(&mode);
    if matches!(mode.as_str(), "rolling-lifetime" | "rolling-classes") {
        let mut stream = connect(port);
        let mut witness = record("mixed", &stream, Vec::new());
        rolling::mixed_client(&mut stream, &dir, &mut witness, mode == "rolling-classes");
        records.push(witness);
    } else if coverage::handles(&mode) {
        records = coverage::clients(&mode, port, &dir, record);
    } else if let Some(workload) = aggregate::workload(&mode) {
        records = aggregate::clients(port, record, workload);
    } else if mode.starts_with("eof-") {
        records = eof::client_records(&mode, &dir, port, record);
    } else if mode.starts_with("timing-") {
        records = timing::client_records(&mode, &dir, port, record);
    } else if !sequences.is_empty() {
        for &(name, sequence) in sequences {
            let mut stream = connect(port);
            let (observed, chunks): (Vec<_>, Vec<_>) = sequence
                .iter()
                .enumerate()
                .map(|(i, &code)| read_response(&mut stream, code, i + 1 == sequence.len(), &dir))
                .unzip();
            let mut witness = record(name, &stream, observed);
            if mode == "caddy-chunked" {
                witness["client_data_chunks"] = json!(chunks);
            }
            records.push(witness);
        }
    } else {
        for &(name, bytes, _, end) in responses(&mode) {
            let mut stream = connect(port);
            stream.write_all(REQUEST).unwrap();
            let mut received = vec![0; bytes.len()];
            let mut start = 0;
            for &cut in sequence::cuts(name) {
                stream.read_exact(&mut received[start..cut]).unwrap();
                fs::write(dir.join(format!("{name}-{cut}")), []).unwrap();
                start = cut;
            }
            stream.read_exact(&mut received[start..]).unwrap();
            assert!(received == bytes.as_bytes(), "unexpected bytes for {name}");
            let mut witness = record(name, &stream, Vec::new());
            witness["client_bytes"] = json!(received.len());
            // Ensure the prefix was delivered before inducing a reset.
            if end == End::Reset {
                fs::write(dir.join(name), []).unwrap();
            }
            witness["close"] = match stream.read(&mut [0]) {
                Ok(0) if end == End::Fin => json!("eof"),
                Err(e) if end == End::Reset && e.kind() == std::io::ErrorKind::ConnectionReset => {
                    json!("reset")
                }
                _ => panic!("unexpected close for {name}"),
            };
            records.push(witness);
        }
    }
    fs::write(
        dir.join("client.json"),
        serde_json::to_vec(&records).unwrap(),
    )
    .unwrap();
}

const REQUEST: &[u8] = b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";

fn controlled_peer(listener: TcpListener, mode: &str, dir: &Path) {
    listener.set_nonblocking(true).unwrap();
    for &(name, bytes, _, end) in responses(mode) {
        let mut accepted = None;
        until(|| {
            accepted = listener.accept().ok();
            accepted.is_some()
        });
        let mut stream = accepted.unwrap().0;
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let mut request = [0; REQUEST.len()];
        stream.read_exact(&mut request).unwrap();
        assert!(request == REQUEST);
        let mut start = 0;
        for &cut in sequence::cuts(name) {
            stream.write_all(&bytes.as_bytes()[start..cut]).unwrap();
            until(|| dir.join(format!("{name}-{cut}")).is_file());
            start = cut;
        }
        stream.write_all(&bytes.as_bytes()[start..]).unwrap();
        if end == End::Reset {
            until(|| dir.join(name).is_file());
            socket2::SockRef::from(&stream)
                .set_linger(Some(Duration::ZERO))
                .unwrap();
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Observation {
    Prefix,
    Sequence,
    Timing,
}

fn compare(
    dir: &Path,
    mode: &str,
    scope: &Scope,
    port: u16,
    exit: i32,
    observation: Observation,
) -> Value {
    let raw = fs::read_to_string(dir.join("report.json")).unwrap();
    let log = fs::read_to_string(dir.join("stderr")).unwrap();
    for marker in [
        PATH_MARKER,
        REQUEST_HEADER,
        REQUEST_BODY,
        RESPONSE_HEADER,
        RESPONSE_BODY,
        "private-content-612",
        "private-ext-725",
        "private-trailer-631",
    ] {
        assert!(
            !raw.contains(marker) && !log.contains(marker),
            "unexpected content in {mode}"
        );
    }
    let mut report: Value = serde_json::from_str(&raw).unwrap();
    let summary = if observation == Observation::Timing {
        let summary = report
            .as_object_mut()
            .unwrap()
            .remove("timing_summary")
            .unwrap();
        aggregate::check_summary(&summary, &report);
        Some(summary)
    } else {
        None
    };
    if observation == Observation::Timing && !mode.starts_with("timing-continuity") {
        for row in report["connections"].as_array_mut().unwrap() {
            if let Some(count) = row
                .as_object_mut()
                .unwrap()
                .remove("repeated_request_segments")
            {
                assert!(count.as_u64().unwrap() > 0);
                assert!(!row["transactions"].as_array().unwrap().is_empty());
            }
        }
    }
    let clients: Vec<Value> =
        serde_json::from_slice(&fs::read(dir.join("client.json")).unwrap()).unwrap();
    if rolling::handles(mode) {
        let lifetime = report
            .as_object_mut()
            .unwrap()
            .remove("lifetime_summary")
            .unwrap();
        let summary = summary.as_ref().unwrap();
        rolling::check_lifetime(mode, &lifetime, summary, &clients);
        if mode == "rolling-classes" {
            return rolling::compare_classes(exit, &report, summary, &lifetime, &clients);
        }
        if mode == "rolling-lifetime" {
            return rolling::compare_mixed(exit, &report, &lifetime, &clients);
        }
    }
    let rows = report["connections"].as_array().unwrap();
    if coverage::handles(mode) {
        return coverage::compare(mode, exit, &report, summary.as_ref().unwrap(), &clients);
    }
    if mode.starts_with("timing-continuity") {
        return continuity::compare(exit, &report, summary.as_ref().unwrap(), &clients);
    }
    if let Some(workload) = aggregate::workload(mode) {
        return aggregate::compare(
            scope,
            port,
            exit,
            &report,
            summary.unwrap(),
            &clients,
            workload,
        );
    }
    if mode.starts_with("eof-") {
        return eof::compare(mode, scope, port, exit, observation, &report, &clients);
    }
    if observation == Observation::Timing {
        if mode == "rolling-caddy" {
            return rolling::compare(exit, &report, summary.as_ref().unwrap(), &clients);
        }
        if !frame_limit::sequences(mode).is_empty() {
            return frame_limit::compare(mode, exit, &report, summary.as_ref().unwrap(), &clients);
        }
        return timing::compare(mode, scope, port, exit, &report, &clients);
    }
    let sequences = caddy_sequences(mode);
    assert_eq!(
        clients.len(),
        if !sequences.is_empty() {
            sequences.len()
        } else {
            responses(mode).len()
        }
    );
    assert_eq!(rows.len(), clients.len());
    let (kind, incomplete) = match observation {
        Observation::Prefix => ("http11_first_response_status", mode == "incomplete"),
        Observation::Sequence => (
            "http11_response_sequence",
            !matches!(mode, "caddy" | "framing" | "caddy-chunked" | "chunked"),
        ),
        Observation::Timing => unreachable!(),
    };
    assert_eq!(exit, if incomplete { 3 } else { 0 }, "{mode}");
    // Pin the complete output shape, not just a search for a few text markers.
    assert!(
        report
            == json!({
                "schema_version":1,"kind":kind,
                "scope":"ipv4_loopback_client_ingress","cgroup":scope.0,"remote_tcp_port":port,
                "incomplete":incomplete,"connections":rows,
                "counters":{"admission_failures":0,"invalid_packets":0,"missing_cookie":0,
                    "unanchored_payload_packets":0}
            }),
        "unexpected HTTP report fields or counters"
    );
    let mut cases = json!({});
    for (index, client) in clients.iter().enumerate() {
        let name = client["name"].as_str().unwrap();
        let row = rows
            .iter()
            .find(|r| r["socket_cookie"] == client["socket_cookie"])
            .expect("missing client socket");
        if observation == Observation::Sequence {
            cases[name] = sequence::compare_row(mode, index, client, row);
            continue;
        }
        let status = if !sequences.is_empty() {
            assert_eq!(client["client_statuses"], json!(sequences[index].1));
            Some(sequences[index].1[0])
        } else {
            responses(mode)[index].2
        };
        let outcome = if status.is_some() {
            "verified_prefix"
        } else {
            "incomplete_prefix"
        };
        let pieces = row["prefix_segments"].as_u64().unwrap();
        assert_eq!(pieces == 0, name == "empty");
        assert!(
            row == &json!({
                "socket_cookie": client["socket_cookie"], "local_port":client["local_port"],
                "prefix_segments":pieces, "outcome":outcome, "status":status,
            }),
            "unexpected report for {name}"
        );
        cases[name] = json!({"status":row["status"],"outcome":row["outcome"]});
        if !sequences.is_empty() {
            cases[name]["client_statuses"] = client["client_statuses"].clone();
        } else {
            cases[name]["client_bytes"] = client["client_bytes"].clone();
            cases[name]["close"] = client["close"].clone();
        }
    }
    json!({"exit":exit,"incomplete":incomplete,"cases":cases,
        "zero_counters":true,"private_fields_absent":true,"detached":true})
}

fn run_case(
    product: &CaptureProduct,
    scope: &Scope,
    dir: &Path,
    mode: &str,
    observation: Observation,
) -> Value {
    fs::create_dir(dir).unwrap();
    let mut listener = Some(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap());
    let port = listener.as_ref().unwrap().local_addr().unwrap().port();
    let reuse = mode.starts_with("timing-reuse-");
    let workload = aggregate::workload(mode);
    let upstream = (workload.is_some()
        || matches!(
            mode,
            "caddy-chunked" | "timing-caddy-cut" | "timing-upload-caddy"
        )
        || (reuse && mode != "timing-reuse-idle"))
        .then(|| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap());
    let server = (coverage::handles(mode)
        || matches!(mode, "rolling-lifetime" | "rolling-classes")
        || !caddy_sequences(mode).is_empty()
        || upstream.is_some()
        || matches!(mode, "timing-caddy" | "timing-reuse-idle" | "eof-caddy"))
    .then(|| {
        drop(listener.take());
        caddy(
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
            dir,
            upstream.as_ref(),
            mode,
        )
    });
    let flags: &[&str] = match observation {
        Observation::Prefix => &[],
        Observation::Sequence => &["--response-sequence"],
        Observation::Timing if rolling::handles(mode) => &["--request-timing", "--rolling"],
        Observation::Timing => &["--request-timing"],
    };
    let mut capture =
        product.start_observer_for("capture-http-status", dir, scope, port, flags, 30);
    if server.is_some() {
        // A client outside this cgroup reaches the same server during capture.
        read_response(&mut connect(port), 503, true, dir);
    }
    let control = workload.map(|workload| (aggregate::control(port), workload));
    let trace = mode
        .starts_with("timing-continuity")
        .then(|| continuity::start(dir, port));
    let mut worker = Process(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "http_status::packages::client",
                "--nocapture",
            ])
            .env("GEWY_HTTP_MODE", mode)
            .env("GEWY_HTTP_PORT", port.to_string())
            .env("GEWY_HTTP_DIR", dir)
            .env("GEWY_HTTP_SCOPE", &scope.0)
            .spawn()
            .unwrap(),
    );
    let mut held = None;
    if let Some(listener) = listener {
        if mode.starts_with("eof-") {
            held = eof::peer(listener, mode, dir);
        } else if observation == Observation::Timing {
            held = timing::peer(listener, mode, dir);
        } else {
            controlled_peer(listener, mode, dir);
        }
    }
    if let (Some(listener), Some((control, workload))) = (upstream.as_ref(), control) {
        aggregate::serve(listener, control, workload);
    } else if let Some(listener) = upstream {
        let partial = matches!(
            mode,
            "timing-upload-caddy" | "timing-reuse-upload" | "timing-reuse-recovered"
        );
        let mut stream = chunked::accept_post(&listener, partial);
        match mode {
            "timing-caddy-cut" => body::send_proxy_prefix(&mut stream, dir),
            "timing-upload-caddy" => held = Some(stream),
            _ if reuse => held = Some(timing::reuse::upstream(stream, mode, dir)),
            _ => chunked::serve_stream(stream, dir),
        }
    }
    let proxy_wait = reuse || mode == "timing-upload-caddy";
    if held.is_some() || proxy_wait {
        until(|| dir.join("stop-before-fin").is_file());
    } else {
        assert!(wait(&mut worker, 15).success(), "{mode}");
    }
    signal(&capture, libc::SIGTERM);
    let exit = wait(&mut capture, 10).code().unwrap();
    detached(scope);
    if let Some(trace) = trace {
        continuity::stop(dir, trace);
    }
    if held.is_some() || proxy_wait {
        if proxy_wait {
            fs::write(dir.join("detached"), []).unwrap();
        }
        drop(held);
        assert!(wait(&mut worker, 10).success(), "{mode}");
    }
    compare(dir, mode, scope, port, exit, observation)
}

fn isolate() -> Scope {
    // Only bring up loopback after verifying this test has its own namespace.
    let original = fs::read_link("/proc/thread-self/ns/net").unwrap();
    assert_eq!(unsafe { libc::unshare(libc::CLONE_NEWNET) }, 0);
    assert_ne!(original, fs::read_link("/proc/thread-self/ns/net").unwrap());
    assert!(
        Command::new("ip")
            .args(["link", "set", "lo", "up"])
            .status()
            .unwrap()
            .success()
    );
    let scope = Scope(PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-http-packages-{}",
        std::process::id()
    )));
    fs::create_dir(&scope.0).unwrap();
    scope
}

#[test]
#[ignore = "Linux root/BPF, Caddy and verified DEB/RPM payloads"]
fn packaged_cli_http() {
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_OUT").unwrap());
    let root = PathBuf::from(std::env::var_os("GEWY_HTTP_PACKAGES").unwrap());
    assert!(out.is_absolute() && root.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let mut products = json!({});
    let mut common = Value::Null;
    for origin in ["workspace", "deb", "rpm"] {
        let dir = out.join(origin);
        fs::create_dir(&dir).unwrap();
        let product = if origin == "workspace" {
            CaptureProduct::workspace()
        } else {
            let pin = format!("GEWY_HTTP_{}_SHA256", origin.to_uppercase());
            CaptureProduct::stage_cli(&root.join(origin), &std::env::var(&pin).expect(&pin), &dir)
        };
        products[origin] = json!({"version":product.checked_version(),
            "cli_sha256":hash(&fs::read(&product.cli).unwrap())});
        let mut cases = json!({});
        for mode in ["caddy", "prefix", "incomplete"] {
            cases[mode] = run_case(&product, &scope, &dir.join(mode), mode, Observation::Prefix);
        }
        let individual = json!({"product":products[origin],"cases":cases});
        if origin == "workspace" {
            common = cases;
        } else {
            assert_eq!(cases, common, "{origin} differs from workspace");
            fs::remove_file(&product.cli).unwrap();
        }
        fs::write(
            dir.join("summary.json"),
            serde_json::to_vec_pretty(&individual).unwrap(),
        )
        .unwrap();
    }
    let summary = json!({"schema_version":1,"arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "caddy_version":command_version(Path::new(CADDY),"version"),
        "caddy_sha256":hash(&fs::read(CADDY).unwrap()),"products":products,"common_cases":common});
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}
