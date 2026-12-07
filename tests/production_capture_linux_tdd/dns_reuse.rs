//! An independent wire client checks CoreDNS answers before comparing CLI metadata.
use super::*;
use std::net::Shutdown;

const TXT: u16 = 0x7411;
const MISSING: u16 = 0x3202;
const MAX_FRAME: usize = 2048;

fn query(id: u16) -> Vec<u8> {
    let mut bytes = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    bytes[..2].copy_from_slice(&id.to_be_bytes());
    let (label, qtype) = match id {
        TXT => ("large", 16),
        MISSING => ("missing", 1),
        _ => panic!("unknown test ID"),
    };
    for part in [label, "fallback", "test"] {
        bytes.push(part.len() as u8);
        bytes.extend(part.bytes());
    }
    bytes.extend([0, 0, qtype, 0, 1]);
    bytes
}

fn framed(bytes: &[u8]) -> Vec<u8> {
    let mut data = (u16::try_from(bytes.len()).unwrap()).to_be_bytes().to_vec();
    data.extend(bytes);
    data
}

fn bounded(s: &TcpStream) {
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
}

fn read_message(s: &mut TcpStream) -> Vec<u8> {
    let mut prefix = [0; 2];
    s.read_exact(&mut prefix).unwrap();
    let length = usize::from(u16::from_be_bytes(prefix));
    assert!((12..=MAX_FRAME).contains(&length));
    let mut message = vec![0; length];
    s.read_exact(&mut message).unwrap();
    message
}

fn metadata(message: &[u8]) -> Value {
    json!({"message_id":u16::from_be_bytes([message[0],message[1]]),
        "message_bytes":message.len(),"tc":message[2]&2!=0,"header_rcode":message[3]&15})
}

fn check_answer(answer: &[u8]) -> u16 {
    let id = u16::from_be_bytes([answer[0], answer[1]]);
    let q = query(id);
    assert_eq!(answer[2] & 0x82, 0x80);
    assert_eq!(answer[4..6], [0, 1]);
    assert_eq!(answer.get(12..q.len()), Some(&q[12..]));
    if id == TXT {
        assert_eq!(answer[3] & 15, 0);
        assert_eq!(answer[6..8], [0, 1]);
        let mut string = vec![200];
        string.extend([b'x'; 200]);
        let data = string.repeat(3);
        assert!(answer.windows(data.len()).any(|w| w == data));
    } else {
        assert_eq!(answer[3] & 15, 3);
        assert_eq!(answer[6..8], [0, 0]);
    }
    id
}

fn partial(case: &str) -> bool {
    matches!(case, "reuse-short-prefix" | "reuse-short-body")
}

#[test]
#[ignore = "internal TCP pipeline client; started only in the isolated DNS suite"]
fn client() {
    enter_client_scope();
    let case = std::env::var("GEWY_DNS_CASE").unwrap();
    let port: u16 = std::env::var("GEWY_DNS_PORT").unwrap().parse().unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    bounded(&s);
    let queries = [query(TXT), query(MISSING)];
    s.write_all(&[framed(&queries[0]), framed(&queries[1])].concat())
        .unwrap();
    let mut answers = Vec::new();
    for _ in 0..if partial(&case) { 1 } else { 2 } {
        let answer = read_message(&mut s);
        check_answer(&answer);
        answers.push(metadata(&answer));
    }
    let ids: Vec<_> = answers
        .iter()
        .map(|a| a["message_id"].as_u64().unwrap() as u16)
        .collect();
    match case.as_str() {
        "reuse-direct" => assert!(ids.contains(&MISSING) && ids.contains(&TXT)),
        "reuse-reverse" => assert_eq!(ids, [MISSING, TXT]),
        _ => assert_eq!(ids, [MISSING]),
    }
    let mut tail = Vec::new();
    if partial(&case) {
        (&mut s)
            .take(MAX_FRAME as u64 + 3)
            .read_to_end(&mut tail)
            .unwrap();
        if case == "reuse-short-prefix" {
            assert_eq!(tail.len(), 1);
        } else {
            assert!((14..=MAX_FRAME + 1).contains(&tail.len()));
            assert_eq!(
                usize::from(u16::from_be_bytes([tail[0], tail[1]])) + 1,
                tail.len()
            );
            assert_eq!(tail[2..4], TXT.to_be_bytes());
        }
    }
    fs::write(out().join(case).join("client.json"),serde_json::to_vec(&json!({
        "local_port":s.local_addr().unwrap().port(),"queries":queries.each_ref().map(|q|metadata(q)),
        "complete_responses":answers,"final_frame_wire_bytes_received":tail.len()
    })).unwrap()).unwrap();
}

fn deliver(listener: TcpListener, case: &str) {
    listener.set_nonblocking(true).unwrap();
    let mut accepted = None;
    until(|| {
        accepted = listener.accept().ok();
        accepted.is_some()
    });
    let (mut subscriber, _) = accepted.unwrap();
    bounded(&subscriber);
    let mut server = TcpStream::connect(("127.0.0.1", 53)).unwrap();
    bounded(&server);
    // Forward both actual queries before reading either real response.
    for id in [TXT, MISSING] {
        let q = read_message(&mut subscriber);
        assert_eq!(q, query(id));
        server.write_all(&framed(&q)).unwrap();
    }
    let mut replies = std::collections::BTreeMap::new();
    for _ in 0..2 {
        let answer = read_message(&mut server);
        assert!(
            replies
                .insert(check_answer(&answer), framed(&answer))
                .is_none()
        );
    }
    let last = &replies[&TXT];
    let keep = match case {
        "reuse-reverse" => last.len(),
        "reuse-short-prefix" => 1,
        "reuse-short-body" => last.len() - 1,
        _ => unreachable!(),
    };
    subscriber
        .write_all(&[&replies[&MISSING][..], &last[..keep]].concat())
        .unwrap();
    subscriber.shutdown(Shutdown::Write).unwrap();
}

pub(super) fn run(scope: &Scope) {
    for case in [
        "reuse-direct",
        "reuse-reverse",
        "reuse-short-prefix",
        "reuse-short-body",
    ] {
        let dir = out().join(case);
        fs::create_dir(&dir).unwrap();
        let listener =
            (case != "reuse-direct").then(|| TcpListener::bind(("127.0.0.1", 0)).unwrap());
        let port = listener
            .as_ref()
            .map_or(53, |l| l.local_addr().unwrap().port());
        let mut capture = start_observer("capture-dns-tcp", &dir, scope, port);
        let mut worker = Process(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "dns_fallback::reuse::client",
                    "--ignored",
                    "--nocapture",
                ])
                .env("GEWY_DNS_SCOPE", &scope.0)
                .env("GEWY_DNS_CASE", case)
                .env("GEWY_DNS_PORT", port.to_string())
                .spawn()
                .unwrap(),
        );
        if let Some(listener) = listener {
            deliver(listener, case);
        }
        assert!(wait(&mut worker, 10).success());
        signal(&capture, libc::SIGTERM);
        assert_eq!(
            wait(&mut capture, 10).code(),
            Some(if partial(case) { 3 } else { 0 }),
            "{case}"
        );
        detached(scope);
        let oracle: Value =
            serde_json::from_slice(&fs::read(dir.join("client.json")).unwrap()).unwrap();
        let raw = fs::read_to_string(dir.join("report.json")).unwrap();
        assert!(!raw.contains("fallback.test") && !raw.contains(&"x".repeat(50)));
        let report: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(report["kind"], "dns_tcp_frames");
        assert_eq!(report["incomplete"], partial(case));
        assert!(
            report["counters"]
                .as_object()
                .unwrap()
                .values()
                .all(|v| v == 0)
        );
        let rows = report["connections"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["local_port"], oracle["local_port"]);
        assert_eq!(
            row["queries"],
            json!({"outcome":"framed","frames":oracle["queries"]})
        );
        let expected = if partial(case) {
            json!({"outcome":"partial_frame","frames":[]})
        } else {
            json!({"outcome":"framed","frames":oracle["complete_responses"]})
        };
        assert_eq!(row["responses"], expected, "{case}");
    }
}
