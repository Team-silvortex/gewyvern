//! Serial keep-alive, not a pipeline: consume the first response before
//! starting a second request on the same socket through Caddy.
use super::*;

pub(super) fn case(mode: &str) -> Case {
    let (name, outcome, statuses) = match mode {
        "timing-reuse-idle" => ("reuse-idle", "framed", json!([200, 404])),
        "timing-reuse-wait" => ("reuse-wait", "awaiting_final", json!([200, null])),
        "timing-reuse-upload" => ("reuse-upload", "partial_request", json!([200])),
        "timing-reuse-response" => ("reuse-response", "partial_response", json!([200, null])),
        "timing-reuse-recovered" => ("reuse-recovered", "framed", json!([200, 203, 404])),
        _ => unreachable!(),
    };
    let requests = match name {
        "reuse-idle" => String::new(),
        "reuse-upload" | "reuse-recovered" => upload::proxy_prefix(),
        _ => format!(
            "POST /{PATH_MARKER}/203 HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nContent-Length: {}\r\n\r\n{REQUEST_BODY}",
            REQUEST_BODY.len()
        ),
    };
    Case {
        name,
        outcome,
        requests,
        replies: String::new(),
        expected: Value::Array(
            statuses
                .as_array()
                .unwrap()
                .iter()
                .map(|s| json!(["POST", [], s]))
                .collect(),
        ),
    }
}

pub(in super::super) fn upstream(mut stream: TcpStream, mode: &str, dir: &Path) -> TcpStream {
    match mode {
        "timing-reuse-upload" | "timing-reuse-wait" => (),
        "timing-reuse-response" => body::send_proxy_prefix(&mut stream, dir),
        "timing-reuse-recovered" => {
            // accept_post already verified the marker at the start of the body.
            receive(&mut stream, &"a".repeat(16384 - REQUEST_BODY.len()));
            fs::write(dir.join("uploaded"), []).unwrap();
            until(|| dir.join("reply").is_file());
            body::send_proxy_prefix(&mut stream, dir);
            until(|| dir.join("finish").is_file());
            stream.write_all(b"fghi").unwrap();
        }
        _ => unreachable!(),
    }
    stream
}

fn pause(stream: &mut TcpStream) -> u64 {
    let before = Instant::now();
    wait_for_read_timeout(stream);
    before.elapsed().as_nanos() as u64
}

pub(super) fn client(
    stream: &mut TcpStream,
    case: &Case,
    dir: &Path,
    record: impl Fn(&str, &TcpStream, Vec<u16>) -> Value,
    start: Instant,
) -> Value {
    let mut statuses = vec![read_response(stream, 200, false, dir).0];
    let cookie = socket2::SockRef::from(&*stream).cookie().unwrap();
    let idle = pause(stream);
    let mut bounds = json!({});
    let mut last_exchange = Instant::now();
    if case.name != "reuse-idle" {
        stream.write_all(case.requests.as_bytes()).unwrap();
    }
    if case.name != "reuse-upload" && case.name != "reuse-idle" {
        bounds["reuse_idle_ns"] = json!([idle, start.elapsed().as_nanos() as u64]);
    }
    match case.name {
        "reuse-idle" => {
            statuses.push(read_response(stream, 404, false, dir).0);
            bounds["reuse_idle_ns"] = json!([idle, start.elapsed().as_nanos() as u64]);
        }
        "reuse-wait" | "reuse-upload" => (),
        "reuse-response" => body::read_proxy_prefix(stream, dir),
        "reuse-recovered" => {
            // Each pause is inside the measured phase. The upper bounds
            // span both endpoint witnesses on either side of that phase.
            let upload = pause(stream);
            let before_tail = Instant::now();
            stream.write_all(&[b'a'; 8192]).unwrap();
            until(|| dir.join("uploaded").is_file());
            bounds["request_body_ns"] = json!([upload, last_exchange.elapsed().as_nanos() as u64]);
            let waiting = pause(stream);
            let before_reply = Instant::now();
            fs::write(dir.join("reply"), []).unwrap();
            body::read_proxy_prefix(stream, dir);
            bounds["final_ttfb_ns"] = json!([waiting, before_tail.elapsed().as_nanos() as u64]);
            let response = pause(stream);
            fs::write(dir.join("finish"), []).unwrap();
            receive(stream, "fghi");
            bounds["response_body_ns"] =
                json!([response, before_reply.elapsed().as_nanos() as u64]);
            statuses.push(203);
            last_exchange = Instant::now();
            statuses.push(read_response(stream, 404, false, dir).0);
        }
        _ => unreachable!(),
    }
    // Bracket the last observed payload independently of the BPF clock.
    let quiet = Instant::now();
    wait_for_read_timeout(stream);
    let lower = quiet.elapsed().as_nanos() as u64;
    fs::write(dir.join("stop-before-fin"), []).unwrap();
    until(|| dir.join("detached").is_file());
    let upper = last_exchange.elapsed().as_nanos() as u64;
    let mut client = record(case.name, stream, statuses);
    assert_eq!(client["socket_cookie"], cookie.to_string());
    client["elapsed_ns"] = json!(start.elapsed().as_nanos() as u64);
    client["quiet_bounds_ns"] = json!([lower, upper]);
    client["phase_bounds_ns"] = bounds;
    client
}

pub(super) fn check_open(name: &str, row: &Value, client: &Value) -> Option<Value> {
    let phase = match name {
        "reuse-idle" | "reuse-recovered" => "idle",
        "reuse-wait" | "read-timeout" => "awaiting_final",
        "reuse-upload" | "upload-wait" | "upload-proxy" => "upload",
        "reuse-response" | "chunk-wait" => "response_body",
        _ => return None,
    };
    let ns = row["open_state"]["quiet_ns"].as_u64().unwrap();
    let (min, max) = if let Some(bounds) = client.get("quiet_bounds_ns") {
        (bounds[0].as_u64().unwrap(), bounds[1].as_u64().unwrap())
    } else {
        (80_000_000, client["elapsed_ns"].as_u64().unwrap())
    };
    assert!(
        (min..=max).contains(&ns),
        "{name}: {ns} outside {min}..={max}"
    );
    Some(json!({"phases":[phase],"quiet_ns":ns}))
}
