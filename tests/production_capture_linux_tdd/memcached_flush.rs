use super::*;
use std::time::Instant;

const FLUSH: u8 = 0x08;
const FLUSHQ: u8 = 0x18;
const DELAY: u32 = 5;
const A: &[u8] = b"PRIVATE_FLUSH_a";
const B: &[u8] = b"PRIVATE_FLUSH_b";

fn set(s: &mut TcpStream, key: &[u8], value: &[u8], id: u32) {
    s.write_all(&request(1, key, value, id)).unwrap();
    response(s, 1, 0, id);
}
fn get(s: &mut TcpStream, key: &[u8], expected: Option<&[u8]>, id: u32) {
    s.write_all(&request(0, key, &[], id)).unwrap();
    let body = response(s, 0, u16::from(expected.is_none()), id);
    if let Some(bytes) = expected {
        assert_eq!(body, bytes, "GET opaque={id}");
    }
}
fn flush_and_fence(s: &mut TcpStream, op: u8, extras: &[u8], id: u32) {
    let mut pipeline = with_extras(op, &[], extras, &[], id);
    pipeline.extend(request(10, &[], &[], id + 1));
    s.write_all(&pipeline).unwrap();
    if op == FLUSH {
        response(s, op, 0, id);
    }
    // A stray FLUSHQ success cannot pass this opcode + opaque check.
    response(s, 10, 0, id + 1);
}

pub(super) fn traffic(s: &mut TcpStream, quiet: bool) {
    let op = if quiet { FLUSHQ } else { FLUSH };
    set(s, A, b"old", 1);
    set(s, B, b"older", 2);
    // Test pre-existing items on the daemon's seconds-resolution clock.
    std::thread::sleep(Duration::from_secs(2));
    get(s, A, Some(b"old"), 3);
    get(s, B, Some(b"older"), 4);
    flush_and_fence(s, op, &[], 5);
    get(s, A, None, 7);
    get(s, B, None, 8);

    set(s, A, b"before", 9);
    get(s, A, Some(b"before"), 10);
    let sent = Instant::now();
    flush_and_fence(s, op, &DELAY.to_be_bytes(), 11);
    let fenced = Instant::now();
    std::thread::sleep(Duration::from_secs(u64::from(DELAY / 2)));
    get(s, A, Some(b"before"), 13);
    set(s, B, b"during", 14);
    get(s, B, Some(b"during"), 15);
    let pre = sent.elapsed();
    assert!(
        pre < Duration::from_secs(u64::from(DELAY - 1)),
        "missed pre-flush window"
    );
    // Wait from the fence, not the send: we know the server has handled the request.
    let wait = Duration::from_secs(u64::from(DELAY) + 1);
    std::thread::sleep(wait.saturating_sub(fenced.elapsed()));
    let post = sent.elapsed();
    get(s, A, None, 16);
    get(s, B, None, 17);
    set(s, A, b"after\0\xff", 18);
    get(s, A, Some(b"after\0\xff"), 19);
    s.write_all(&request(10, &[], &[], 20)).unwrap();
    response(s, 10, 0, 20);
    let dir = PathBuf::from(std::env::var_os("GEWY_MC_DIR").unwrap());
    fs::write(
        dir.join("client-clock.json"),
        json!({
            "delay_seconds":DELAY,
            "last_pre_flush_read_ms":pre.as_millis(),
            "first_post_flush_read_ms":post.as_millis()
        })
        .to_string(),
    )
    .unwrap();
}

pub(in super::super) fn events(quiet: bool) -> Vec<Value> {
    let ack = |op, result| json!({"operation":op,"status":0,"result":result});
    let hit = |n| json!({"operation":"get","status":0,"result":"hit","value_bytes":n});
    let miss = json!({"operation":"get","status":1,"result":"miss"});
    let set = || ack("set", "stored");
    let noop = || ack("noop", "ok");
    let mut events = vec![set(), set(), hit(3), hit(5)];
    if !quiet {
        events.push(ack("flush", "ok"));
    }
    events.extend([noop(), miss.clone(), miss.clone(), set(), hit(6)]);
    if !quiet {
        events.push(ack("flush", "ok"));
    }
    events.extend([
        noop(),
        hit(6),
        set(),
        hit(6),
        miss.clone(),
        miss,
        set(),
        hit(7),
        noop(),
    ]);
    events
}
