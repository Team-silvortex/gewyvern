//! An independent wire client checks CoreDNS answers before comparing CLI metadata.
use super::*;
use std::net::Shutdown;

const TXT: u16 = 0x7411;
const MISSING: u16 = 0x3202;
const A: u16 = 0x2801;
const AAAA: u16 = 0x2802;
const PRIVATE_NAME: u16 = 0x2810;
const PRIVATE_ROOT: u16 = 0x2811;
const MAX_FRAME: usize = 2048;

fn ids(case: &str) -> [u16; 2] {
    match case {
        "reuse-address-types" => [A, AAAA],
        "reuse-private-codes" | "reuse-class-cut" => [PRIVATE_NAME, PRIVATE_ROOT],
        _ => [TXT, MISSING],
    }
}

fn query(id: u16) -> Vec<u8> {
    let mut bytes = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    bytes[..2].copy_from_slice(&id.to_be_bytes());
    let (label, qtype, qclass): (&str, u16, u16) = match id {
        TXT => ("large", 16, 1),
        MISSING => ("missing", 1, 1),
        A => ("ns", 1, 1),
        AAAA => ("ns", 28, 1),
        PRIVATE_NAME => ("opaque", 0xff05, 0xff20),
        PRIVATE_ROOT => ("", 0xff30, 0xff06),
        _ => panic!("unknown test ID"),
    };
    if !label.is_empty() {
        for part in [label, "fallback", "test"] {
            bytes.push(part.len() as u8);
            bytes.extend(part.bytes());
        }
    }
    bytes.push(0);
    bytes.extend(qtype.to_be_bytes());
    bytes.extend(qclass.to_be_bytes());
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

fn read_split_root(s: &mut TcpStream) -> Vec<u8> {
    let n = query(PRIVATE_ROOT).len();
    let mut bytes = vec![0; n + 2];
    let mut start = 0;
    for (end, marker) in [(n - 1, "type-high"), (n + 1, "class-high")] {
        s.read_exact(&mut bytes[start..end]).unwrap();
        fs::write(out().join("reuse-private-codes").join(marker), []).unwrap();
        start = end;
    }
    s.read_exact(&mut bytes[start..]).unwrap();
    assert_eq!(bytes[..2], (n as u16).to_be_bytes());
    bytes.split_off(2)
}

fn metadata(message: &[u8]) -> Value {
    let mut labels = &message[12..];
    while labels[0] != 0 {
        labels = &labels[1 + usize::from(labels[0])..];
    }
    json!({"message_id":u16::from_be_bytes([message[0],message[1]]),
        "question_type":u16::from_be_bytes([labels[1],labels[2]]),
        "question_class":u16::from_be_bytes([labels[3],labels[4]]),
        "message_bytes":message.len(),"tc":message[2]&2!=0,"header_rcode":message[3]&15})
}

// The answer owner can be an uncompressed name or end in a compression pointer.
// Its RDATA is not necessarily at the end of the DNS message.
fn first_a_rdata(answer: &[u8], mut offset: usize) -> &[u8] {
    loop {
        let n = answer[offset];
        offset += 1;
        if n == 0 {
            break;
        }
        if n & 0xc0 == 0xc0 {
            let ptr = (usize::from(n & 63) << 8) | usize::from(answer[offset]);
            assert!(ptr < offset - 1);
            offset += 1;
            break;
        }
        assert!(n <= 63);
        offset += usize::from(n);
    }
    assert_eq!(&answer[offset..offset + 4], &[0, 1, 0, 1]); // A, IN
    assert_eq!(&answer[offset + 8..offset + 10], &[0, 4]);
    &answer[offset + 10..offset + 14]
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
    } else if id == MISSING {
        assert_eq!(answer[3] & 15, 3);
        assert_eq!(answer[6..8], [0, 0]);
    } else {
        assert_eq!(answer[3] & 15, 0);
        if id == A {
            assert_eq!(answer[6..8], [0, 1]);
            assert_eq!(first_a_rdata(answer, q.len()), [127, 0, 0, 1]);
        } else {
            assert_eq!(answer[6..8], [0, 0]);
        }
    }
    id
}

fn partial(case: &str) -> bool {
    matches!(
        case,
        "reuse-short-prefix" | "reuse-short-body" | "reuse-class-cut"
    )
}

#[test]
#[ignore = "internal TCP pipeline client; started only in the isolated DNS suite"]
fn client() {
    enter_client_scope();
    let case = std::env::var("GEWY_DNS_CASE").unwrap();
    let port: u16 = std::env::var("GEWY_DNS_PORT").unwrap().parse().unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    bounded(&s);
    let pair = ids(&case);
    let queries = pair.map(query);
    s.write_all(&[framed(&queries[0]), framed(&queries[1])].concat())
        .unwrap();
    let mut answers = Vec::new();
    let mut answer_counts = Vec::new();
    for ix in 0..if partial(&case) { 1 } else { 2 } {
        let answer = if case == "reuse-private-codes" && ix == 1 {
            read_split_root(&mut s)
        } else {
            read_message(&mut s)
        };
        check_answer(&answer);
        answers.push(metadata(&answer));
        answer_counts.push(u16::from_be_bytes([answer[6], answer[7]]));
    }
    let ids: Vec<_> = answers
        .iter()
        .map(|a| a["message_id"].as_u64().unwrap() as u16)
        .collect();
    match case.as_str() {
        "reuse-direct" | "reuse-address-types" => assert!(pair.iter().all(|id| ids.contains(id))),
        "reuse-private-codes" => assert_eq!(ids, pair),
        "reuse-class-cut" => assert_eq!(ids, [PRIVATE_NAME]),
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
            assert_eq!(
                tail[2..4],
                if case == "reuse-class-cut" {
                    PRIVATE_ROOT
                } else {
                    TXT
                }
                .to_be_bytes()
            );
        }
    }
    fs::write(out().join(case).join("client.json"),serde_json::to_vec(&json!({
        "local_port":s.local_addr().unwrap().port(),"queries":queries.each_ref().map(|q|metadata(q)),
        "complete_responses":answers,"client_answer_counts_in_receive_order":answer_counts,
        "final_frame_wire_bytes_received":tail.len()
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
    if matches!(case, "reuse-private-codes" | "reuse-class-cut") {
        // A controlled echo peer, not CoreDNS support for private-use codes.
        for id in ids(case) {
            let mut message = read_message(&mut subscriber);
            assert_eq!(message, query(id));
            message[2] = 0x81;
            let mut frame = framed(&message);
            if case == "reuse-private-codes" && id == PRIVATE_ROOT {
                // Acknowledgements use files, never extra bytes on the DNS socket.
                let n = frame.len();
                let mut start = 0;
                for (end, marker) in [(n - 3, "type-high"), (n - 1, "class-high")] {
                    subscriber.write_all(&frame[start..end]).unwrap();
                    until(|| out().join(case).join(marker).is_file());
                    start = end;
                }
                subscriber.write_all(&frame[start..]).unwrap();
                continue;
            } else if case == "reuse-class-cut" && id == PRIVATE_ROOT {
                frame.pop();
            }
            subscriber.write_all(&frame).unwrap();
        }
        subscriber.shutdown(Shutdown::Write).unwrap();
        return;
    }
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

pub(super) fn run(product: &CaptureProduct, scope: &Scope) -> Value {
    let mut results = json!({});
    for case in [
        "reuse-direct",
        "reuse-reverse",
        "reuse-short-prefix",
        "reuse-short-body",
        "reuse-address-types",
        "reuse-private-codes",
        "reuse-class-cut",
    ] {
        let dir = out().join(case);
        fs::create_dir(&dir).unwrap();
        let listener = (!matches!(case, "reuse-direct" | "reuse-address-types"))
            .then(|| TcpListener::bind(("127.0.0.1", 0)).unwrap());
        let port = listener
            .as_ref()
            .map_or(53, |l| l.local_addr().unwrap().port());
        let mut capture = product.start_observer_for("capture-dns-tcp", &dir, scope, port, &[], 30);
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
        let exit = wait(&mut capture, 10).code();
        assert_eq!(exit, Some(if partial(case) { 3 } else { 0 }), "{case}");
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
        // Direct pipelining may complete in either order. The comparison above
        // checks this run's wire order, not a previous run's scheduling.
        results[case] = json!({
            "exit":exit, "incomplete":report["incomplete"],
            "queries":row["queries"]["frames"].as_array().unwrap().len(),
            "client_complete_replies":oracle["complete_responses"].as_array().unwrap().len(),
            "reported_replies":row["responses"]["frames"].as_array().unwrap().len(),
            "outcome":row["responses"]["outcome"], "detached":true,
        });
    }
    results
}
