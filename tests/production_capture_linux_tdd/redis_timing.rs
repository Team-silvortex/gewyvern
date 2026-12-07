use super::*;

pub(super) const KEY: &[u8] = b"private-timing-key";

pub(super) fn release(sock: &mut TcpStream, token: &str, dir: &Path) {
    tx::exchange(sock, &command(&[b"AUTH", token.as_bytes()]), b"+OK\r\n");
    until(|| dir.join("release-ready").is_file());
    tx::exchange(sock, &command(&[b"RPUSH", KEY, b"value"]), b":1\r\n");
}

pub(super) fn client(case: &str, sock: &mut TcpStream, dir: &Path) {
    let ping = command(&[b"PING"]);
    sock.set_nodelay(true).unwrap();
    match case {
        "timing_serial" => {
            tx::exchange(sock, &command(&[b"get", KEY]), b"$-1\r\n");
            for (verb, timeout, file) in [
                (b"bLpOp", b"0.15", "short_ns"),
                (b"BRPOP", b"0.75", "long_ns"),
            ] {
                let req = command(&[verb, KEY, timeout]);
                let start = std::time::Instant::now();
                tx::exchange(sock, &req, b"*-1\r\n");
                fs::write(dir.join(file), start.elapsed().as_nanos().to_string()).unwrap();
            }
            tx::exchange(sock, &ping, b"+PONG\r\n");
        }
        "timing_pipeline" => {
            tx::exchange(sock, &[ping.clone(), ping].concat(), b"+PONG\r\n+PONG\r\n")
        }
        "timing_overlap" => {
            sock.write_all(&command(&[b"BLPOP", KEY, b"4"])).unwrap();
            sock.write_all(&ping).unwrap();
            fs::write(dir.join("release-ready"), []).unwrap();
            let mut expected = command(&[KEY, b"value"]);
            expected.extend(b"+PONG\r\n");
            tx::exchange(sock, &[], &expected);
        }
        "timing_split" => {
            sock.write_all(&ping[..4]).unwrap();
            std::thread::sleep(Duration::from_millis(20));
            tx::exchange(sock, &ping[4..], b"+PONG\r\n");
        }
        "timing_limit" => {
            for _ in 0..8 {
                tx::exchange(sock, &ping, b"+PONG\r\n");
            }
        }
        _ => unreachable!(),
    }
}

pub(super) fn check_samples<'a>(row: &'a Value, verbs: &[&str]) -> &'a [Value] {
    assert_eq!(row["timing"]["status"], "measured", "{row}");
    let samples = row["timing"]["samples"].as_array().unwrap();
    assert_eq!(samples.len(), verbs.len());
    for (i, verb) in verbs.iter().enumerate() {
        assert_eq!(samples[i]["command"], *verb);
        assert_eq!(samples[i]["reply_index"], i);
        assert!(samples[i]["elapsed_ns"].as_u64().unwrap() > 0);
    }
    samples
}

pub(super) fn check(case: &str, row: &Value, dir: &Path) {
    let timing = &row["timing"];
    assert_eq!(row["outcome"], "framed");
    assert!(!row.to_string().contains("private-"));
    if case == "timing_serial" {
        let samples = check_samples(row, &["AUTH", "GET", "BLPOP", "BRPOP", "PING"]);
        for (i, min, file) in [(2, 100_000_000, "short_ns"), (3, 700_000_000, "long_ns")] {
            let ns: u64 = fs::read_to_string(dir.join(file)).unwrap().parse().unwrap();
            let wait = samples[i]["elapsed_ns"].as_u64().unwrap();
            assert!((min..=ns).contains(&wait), "capture {wait}, client {ns}");
            assert_eq!(row["replies"][i], json!({"type":"null_array"}));
        }
        return;
    }
    let (reason, replies) = match case {
        "timing_pipeline" => ("request_not_isolated", 3),
        "timing_split" => ("request_not_isolated", 2),
        "timing_overlap" => ("overlap_or_order", 3),
        "timing_limit" => ("sample_limit", 9),
        "timing_pubsub" => ("unsupported_command", 13),
        _ => unreachable!(),
    };
    assert_eq!(
        timing,
        &json!({"status":"unavailable","reason":reason}),
        "{row}"
    );
    assert_eq!(row["replies"].as_array().unwrap().len(), replies);
}
