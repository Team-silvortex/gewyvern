use super::*;

pub(super) fn check(dir: &Path) {
    let settings = [0, 0, 0, 4, 0, 0, 0, 0, 0];
    let rst = [0, 0, 4, 3, 0, 0, 0, 0, 1, 0, 0, 0, 8];
    let mut decoy = rst;
    decoy[8] = 7;
    let framed = [
        &b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"[..],
        &settings,
        &[0, 0, 1, 1, 4, 0, 0, 0, 1, 0x83],
        &[0, 0, 13, 0, 0, 0, 0, 0, 1],
        &decoy,
        &rst,
    ]
    .concat();
    let truncated = [&framed[..], &rst[..12]].concat();
    let mut wrong = framed.clone();
    wrong[23] = 0;
    let outbound_push = [&framed[..], &[0, 0, 4, 5, 4, 0, 0, 0, 1, 0, 0, 0, 2]].concat();
    let cases = [
        (&framed, "framed"),
        (&truncated, "partial_frame"),
        (&wrong, "unsupported_type"),
        (&outbound_push, "malformed_frame"),
    ];
    let wires = cases.map(|(bytes, _)| (bytes.as_slice(), settings.as_slice()));
    for ((bytes, outcome), r) in cases
        .into_iter()
        .zip(observe(dir, "--client-resets", &wires))
    {
        assert_eq!(r["server"]["outcome"], "framed");
        assert_eq!(r["server"]["events"], json!([]));
        assert_eq!(r["client"]["outcome"], outcome);
        if outcome == "framed" {
            assert_eq!(r["client"]["payload_segments"], bytes.len());
            assert_eq!(
                r["client"]["events"],
                json!([{"type":"rst_stream","stream_id":1,"error_code":8}])
            );
        } else {
            assert_eq!(r["client"]["events"], json!([]));
        }
    }
}

// Both endpoints are byte transports; only the production observer parses these fixtures.
pub(super) fn observe(dir: &Path, option: &str, wires: &[(&[u8], &[u8])]) -> Vec<Value> {
    fs::create_dir(dir).unwrap();
    let scope = Scope(
        format!(
            "/sys/fs/cgroup/gewyvern-production-test-h2-out-{}",
            std::process::id()
        )
        .into(),
    );
    fs::create_dir(&scope.0).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut capture = start_observer_with("capture-http2", dir, &scope, port, &[option]);
    let mut ports = Vec::new();
    for &(bytes, replies) in wires {
        let mut client = Process(
            peer("send-wire")
                .arg(port.to_string())
                .stdin(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        fs::write(scope.0.join("cgroup.procs"), client.0.id().to_string()).unwrap();
        let mut input = client.0.stdin.take().unwrap();
        input.write_all(&bytes[..1]).unwrap();
        let mut accepted = None;
        until(|| {
            accepted = listener.accept().ok();
            accepted.is_some()
        });
        let (mut s, addr) = accepted.unwrap();
        ports.push(addr.port());
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        for (i, byte) in bytes.iter().enumerate() {
            if i != 0 {
                input.write_all(&[*byte]).unwrap();
            }
            let mut got = [0];
            s.read_exact(&mut got).unwrap();
            assert_eq!(got[0], *byte);
        }
        s.write_all(replies).unwrap();
        drop(input);
        s.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(wait(&mut client, 10).success());
    }
    signal(&capture, libc::SIGTERM);
    assert_eq!(wait(&mut capture, 10).code(), Some(3));
    detached(&scope);
    let report: Value =
        serde_json::from_slice(&fs::read(dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["incomplete"], true);
    let rows = report["connections"].as_array().unwrap();
    assert_eq!(rows.len(), wires.len());
    assert!(
        report["counters"]
            .as_object()
            .unwrap()
            .values()
            .all(|v| v == 0)
    );
    ports
        .into_iter()
        .map(|port| {
            rows.iter()
                .find(|r| r["local_port"] == port)
                .unwrap()
                .clone()
        })
        .collect()
}
