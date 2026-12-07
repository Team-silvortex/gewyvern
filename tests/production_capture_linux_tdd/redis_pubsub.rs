use super::*;
use tx::exchange;

const CHANNEL: &[u8] = b"private-redis-pubsub:channel";
const PATTERN: &[u8] = b"private-redis-pubsub:*";
const KEY: &[u8] = b"private-redis-pubsub-key";
const MESSAGE: &[u8] = b"-ERR private-binary\x00\xff\r\n*3\r\n";

#[derive(Clone, Copy)]
pub(super) enum Route {
    Channel,
    Pattern,
}

impl Route {
    pub(super) fn for_case(case: &str) -> Option<Self> {
        match case {
            "pubsub_keep_channel" | "timing_pubsub" => Some(Self::Channel),
            "pubsub_keep_pattern" => Some(Self::Pattern),
            _ => None,
        }
    }
    fn other(self) -> Self {
        match self {
            Self::Channel => Self::Pattern,
            Self::Pattern => Self::Channel,
        }
    }
    fn delivery(self, payload: &[u8]) -> Vec<u8> {
        // These pushed arrays, like commands, consist entirely of bulk strings.
        match self {
            Self::Channel => command(&[b"message", CHANNEL, payload]),
            Self::Pattern => command(&[b"pmessage", PATTERN, CHANNEL, payload]),
        }
    }
    fn update(self, sock: &mut TcpStream, subscribe: bool, count: u8) {
        let (verb, target): (&[u8], &[u8]) = match (self, subscribe) {
            (Self::Channel, true) => (b"subscribe", CHANNEL),
            (Self::Pattern, true) => (b"psubscribe", PATTERN),
            (Self::Channel, false) => (b"unsubscribe", CHANNEL),
            (Self::Pattern, false) => (b"punsubscribe", PATTERN),
        };
        let mut ack = b"*3\r\n".to_vec();
        ack.extend(bulk(verb));
        ack.extend(bulk(target));
        ack.extend(format!(":{count}\r\n").bytes());
        exchange(sock, &command(&[verb, target]), &ack);
    }
}

pub(super) fn subscriber(sock: &mut TcpStream, dir: &Path, keep: Route) {
    Route::Channel.update(sock, true, 1);
    Route::Pattern.update(sock, true, 2);
    exchange(
        sock,
        &command(&[b"PING", b"private-echo"]),
        &command(&[b"pong", b"private-echo"]),
    );
    fs::write(dir.join("both-active"), []).unwrap();

    let direct = Route::Channel.delivery(MESSAGE);
    let pattern = Route::Pattern.delivery(MESSAGE);
    let mut got = vec![0; direct.len() + pattern.len()];
    sock.read_exact(&mut got).unwrap();
    // Do not prescribe an order between channel and pattern delivery.
    let arities = if got.starts_with(&direct) {
        assert_eq!(&got[direct.len()..], pattern);
        [3, 4]
    } else {
        assert!(got.starts_with(&pattern));
        assert_eq!(&got[pattern.len()..], direct);
        [4, 3]
    };
    keep.other().update(sock, false, 1);
    fs::write(dir.join("one-active"), []).unwrap();
    exchange(sock, &[], &keep.delivery(b""));
    keep.update(sock, false, 0);
    fs::write(dir.join("none-active"), []).unwrap();
    until(|| dir.join("publisher-done").is_file());

    let mut req = command(&[b"PING"]);
    req.extend(command(&[b"GET", KEY]));
    req.extend(command(&[b"INCR", KEY]));
    req.extend(command(&[b"PING"]));
    let mut expected = b"+PONG\r\n".to_vec();
    expected.extend(bulk(DECOY));
    expected.extend(b"-ERR value is not an integer or out of range\r\n+PONG\r\n");
    exchange(sock, &req, &expected);
    fs::write(
        dir.join("client.json"),
        serde_json::to_vec(&json!({"overlap_arities":arities})).unwrap(),
    )
    .unwrap();
}

pub(super) fn publish(sock: &mut TcpStream, token: &str, dir: &Path) {
    exchange(sock, &command(&[b"AUTH", token.as_bytes()]), b"+OK\r\n");
    exchange(sock, &command(&[b"SET", KEY, DECOY]), b"+OK\r\n");
    for (marker, payload, recipients) in [
        ("both-active", MESSAGE, 2),
        ("one-active", b"".as_slice(), 1),
        ("none-active", b"private-no-subscriber".as_slice(), 0),
    ] {
        until(|| dir.join(marker).is_file());
        exchange(
            sock,
            &command(&[b"PUBLISH", CHANNEL, payload]),
            format!(":{recipients}\r\n").as_bytes(),
        );
    }
    fs::write(dir.join("publisher-done"), []).unwrap();
}

pub(super) fn check(keep: Route, dir: &Path, report: &Value) {
    let row = &report["connections"][0];
    let client: Value =
        serde_json::from_slice(&fs::read(dir.join("client.json")).unwrap()).unwrap();
    let pair: [u8; 2] = serde_json::from_value(client["overlap_arities"].clone()).unwrap();
    assert!(matches!(pair, [3, 4] | [4, 3]));
    let array = |elements: u8| json!({"type":"array","elements":elements,"error_frames":0});
    let one = match keep {
        Route::Channel => 3,
        Route::Pattern => 4,
    };
    let simple = json!({"type":"simple_string"});
    assert_eq!(row["outcome"], "framed");
    assert_eq!(
        row["replies"],
        json!([simple, array(3), array(3), array(2),
        array(pair[0]), array(pair[1]), array(3), array(one), array(3),
        simple, {"type":"bulk_string","bytes":DECOY.len()}, {"type":"error"}, simple])
    );
    let report = report.to_string();
    for private in [
        "private-redis",
        "private-binary",
        "private-echo",
        "private-no-subscriber",
        "not an error",
        "not an integer",
    ] {
        assert!(!report.contains(private), "private Redis field in report");
    }
}
