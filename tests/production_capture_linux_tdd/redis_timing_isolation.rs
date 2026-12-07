use super::*;
use tx::exchange;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Pipeline,
    Limit,
    Loss,
}

impl Case {
    pub(super) fn named(name: &str) -> Option<Self> {
        match name {
            "timing_isolated_pipeline" => Some(Self::Pipeline),
            "timing_isolated_limit" => Some(Self::Limit),
            "timing_unanchored_loss" => Some(Self::Loss),
            _ => None,
        }
    }

    pub(super) fn client(
        self,
        connect: impl Fn() -> TcpStream,
        mut pre: Option<TcpStream>,
        token: &str,
        dir: &Path,
    ) {
        let (mut waiter, mut pipeline, mut reader) = (connect(), connect(), connect());
        for sock in [&waiter, &pipeline, &reader].into_iter().chain(pre.iter()) {
            sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            sock.set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            sock.set_nodelay(true).unwrap();
        }
        let port = |s: &TcpStream| s.local_addr().unwrap().port();
        fs::write(
            dir.join("ports.json"),
            serde_json::to_vec(&[port(&waiter), port(&pipeline), port(&reader)]).unwrap(),
        )
        .unwrap();
        let ping = command(&[b"PING"]);
        let auth = command(&[b"AUTH", token.as_bytes()]);
        exchange(&mut waiter, &auth, b"+OK\r\n");
        let pop = command(&[b"BLPOP", timing::KEY, b"4"]);
        let start = std::time::Instant::now();
        waiter.write_all(&pop).unwrap();

        // Other sockets complete requests while this pop cannot receive its reply.
        exchange(&mut pipeline, &auth, b"+OK\r\n");
        let n = if self == Self::Limit { 32 } else { 2 };
        exchange(&mut pipeline, &ping.repeat(n), &b"+PONG\r\n".repeat(n));
        exchange(&mut reader, &ping, b"-NOAUTH Authentication required.\r\n");
        exchange(&mut reader, &auth, b"+OK\r\n");
        exchange(
            &mut reader,
            &command(&[b"GET", b"private-isolated-absent"]),
            b"$-1\r\n",
        );
        fs::write(dir.join("release-ready"), []).unwrap();

        exchange(&mut waiter, &[], &command(&[timing::KEY, b"value"]));
        fs::write(
            dir.join("client_wait_ns"),
            start.elapsed().as_nanos().to_string(),
        )
        .unwrap();
        exchange(&mut waiter, &ping, b"+PONG\r\n");
        // Introduce the unattributable exchange only after all measured exchanges finish.
        if let Some(s) = &mut pre {
            exchange(s, &ping, b"-NOAUTH Authentication required.\r\n");
        }
    }

    pub(super) fn check(self, dir: &Path, report: &Value, exit: Option<i32>) {
        let partial = self != Self::Pipeline;
        assert_eq!(exit, Some(if partial { 3 } else { 0 }), "{report}");
        assert_eq!(report["incomplete"], partial);
        assert_eq!(
            report["counters"],
            json!({"unanchored_payload_packets":if self == Self::Loss {2} else {0},
            "missing_cookie":0,"admission_failures":0,"invalid_packets":0})
        );
        assert!(!report.to_string().contains("private-"));
        let ports: [u16; 3] =
            serde_json::from_slice(&fs::read(dir.join("ports.json")).unwrap()).unwrap();
        let rows = report["connections"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        let [waiter, pipeline, reader] = ports.map(|port| {
            rows.iter()
                .find(|r| r["local_port"] == port)
                .expect("tracked local port")
        });
        let cookies: std::collections::BTreeSet<_> = [waiter, pipeline, reader]
            .map(|r| r["socket_cookie"].as_str().unwrap().parse::<u64>().unwrap())
            .into_iter()
            .collect();
        assert_eq!(cookies.len(), 3);
        assert!(!cookies.contains(&0));
        let simple = json!({"type":"simple_string"});
        assert_eq!(
            waiter["replies"],
            json!([simple,{"type":"array","elements":2,"error_frames":0},simple])
        );
        assert_eq!(
            reader["replies"],
            json!([{"type":"error"},simple,{"type":"null_bulk"}])
        );
        assert_eq!(waiter["outcome"], "framed");
        assert_eq!(reader["outcome"], "framed");
        if self == Self::Limit {
            assert_eq!(pipeline["outcome"], "limit_reached");
            assert_eq!(pipeline["replies"], json!([]));
        } else {
            assert_eq!(pipeline["outcome"], "framed");
            assert_eq!(pipeline["replies"], json!([simple, simple, simple]));
        }
        let unavailable = |reason: &str| json!({"status":"unavailable","reason":reason});
        if self == Self::Loss {
            for row in rows {
                assert_eq!(row["timing"], unavailable("capture_loss"));
            }
        } else {
            assert_eq!(
                pipeline["timing"],
                unavailable(if self == Self::Limit {
                    "uncertain_stream"
                } else {
                    "request_not_isolated"
                })
            );
            let blocked = timing::check_samples(waiter, &["AUTH", "BLPOP", "PING"]);
            let nested_ns: u64 = timing::check_samples(reader, &["PING", "AUTH", "GET"])
                .iter()
                .map(|s| s["elapsed_ns"].as_u64().unwrap())
                .sum();
            let wait_ns = blocked[1]["elapsed_ns"].as_u64().unwrap();
            let client_ns: u64 = fs::read_to_string(dir.join("client_wait_ns"))
                .unwrap()
                .parse()
                .unwrap();
            assert!(
                (nested_ns..=client_ns).contains(&wait_ns),
                "reader sum {nested_ns}, BLPOP {wait_ns}, client {client_ns}"
            );
        }
    }
}
