use super::*;

#[path = "memcached_flush.rs"]
pub(super) mod flush;
#[path = "memcached_keyed_get.rs"]
pub(super) mod keyed_get;
#[path = "memcached_quiet_concat.rs"]
mod quiet_concat;
#[path = "memcached_stat.rs"]
pub(super) mod stat;
#[path = "memcached_touch.rs"]
pub(super) mod touch;

const FLAGS: [u8; 4] = [0x12, 0x34, 0x56, 0x78];
pub(super) const LARGE: usize = 96 * 1024;
const SETQ: u8 = 0x11;
const ADDQ: u8 = 0x12;
const REPLACEQ: u8 = 0x13;
const DELETEQ: u8 = 0x14;
fn request(op: u8, key: &[u8], data: &[u8], id: u32) -> Vec<u8> {
    let mut storage_extras = [0; 8];
    storage_extras[..4].copy_from_slice(&FLAGS);
    let extras: &[u8] = if matches!(op, 1..=3 | SETQ | ADDQ | REPLACEQ) {
        &storage_extras
    } else {
        &[]
    };
    with_extras(op, key, extras, data, id)
}
fn with_extras(op: u8, key: &[u8], extras: &[u8], data: &[u8], id: u32) -> Vec<u8> {
    let mut h = vec![0u8; 24];
    h[0] = 0x80;
    h[1] = op;
    h[2..4].copy_from_slice(&(key.len() as u16).to_be_bytes());
    h[4] = extras.len().try_into().unwrap();
    h[8..12].copy_from_slice(&((extras.len() + key.len() + data.len()) as u32).to_be_bytes());
    h[12..16].copy_from_slice(&id.to_be_bytes());
    h.extend(extras);
    h.extend(key);
    h.extend(data);
    h
}
fn response(s: &mut TcpStream, op: u8, status: u16, id: u32) -> Vec<u8> {
    response_with_cas(s, op, status, id).1
}
fn response_with_cas(s: &mut TcpStream, op: u8, status: u16, id: u32) -> ([u8; 8], Vec<u8>) {
    let (h, mut body) = response_frame(s, op, status, id);
    assert_eq!(&h[2..4], &[0, 0]);
    let cas = h[16..24].try_into().unwrap();
    if status == 0 && matches!(op, 0 | 9 | touch::TOUCH | touch::GAT | touch::GATQ) {
        assert_eq!(h[4], 4);
        if op == touch::TOUCH {
            assert_eq!(body.len(), 4);
        }
        assert_eq!(&body[..4], &FLAGS);
        return (cas, body.split_off(4));
    }
    assert_eq!(h[4], 0);
    if status == 0 && matches!(op, 5 | 6) {
        assert_eq!(body.len(), 8);
    } else if status == 0 && op != 11 {
        assert!(body.is_empty());
    }
    (cas, body)
}
fn response_frame(s: &mut TcpStream, op: u8, status: u16, id: u32) -> ([u8; 24], Vec<u8>) {
    let mut h = [0; 24];
    s.read_exact(&mut h).unwrap();
    assert_eq!(&h[..2], &[0x81, op]);
    assert_eq!(h[5], 0);
    assert_eq!(u16::from_be_bytes([h[6], h[7]]), status);
    assert_eq!(&h[12..16], &id.to_be_bytes());
    let n = u32::from_be_bytes(h[8..12].try_into().unwrap()) as usize;
    assert!(n <= 2 * 1024 * 1024);
    let mut body = vec![0; n];
    s.read_exact(&mut body).unwrap();
    (h, body)
}
pub(super) fn noop(s: &mut TcpStream) {
    s.write_all(&request(10, b"", b"", 42)).unwrap();
    response(s, 10, 0, 42);
}
pub(super) fn traffic(s: &mut TcpStream, case: &str) {
    match case {
        "stat-series" => stat::traffic(s),
        "quit" | "quitq" | "quitq-only" => {
            if case != "quitq-only" {
                noop(s);
            }
            let op = if case == "quit" { 0x07 } else { 0x17 };
            s.write_all(&request(op, b"", b"", 77)).unwrap();
            if case == "quit" {
                response(s, op, 0, 77);
            }
            assert_eq!(s.read(&mut [0]).unwrap(), 0, "{case}: expected orderly EOF");
        }
        "counters" => counters(s),
        "quiet-counters" => quiet_counters(s),
        "quiet-mutations" => quiet_mutations(s),
        "quiet-concat" => quiet_concat::traffic(s),
        "keyed-get" => keyed_get::traffic(s),
        "touch-expiry" => touch::traffic(s),
        "flush" | "flushq" => flush::traffic(s, case == "flushq"),
        "mixed" => {
            let mut decoy = [0u8; 28];
            decoy[..2].copy_from_slice(&[0x81, 0]);
            decoy[7] = 1;
            decoy[24..].copy_from_slice(b"\xff\0\r\n");
            let large: Vec<u8> = decoy.into_iter().cycle().take(LARGE).collect();
            let oversized = vec![0; 1024 * 1024 + 4096];
            let requests: &[(u8, &[u8], &[u8])] = &[
                (0, b"missing", b""),
                (1, b"empty", b""),
                (0, b"empty", b""),
                (1, b"large", &large),
                (2, b"large", b"x"),
                (3, b"missing", b"x"),
                (14, b"missing", b"x"),
                (1, b"huge", &oversized),
                (0, b"large", b""),
                (9, b"missing", b""),
                (9, b"empty", b""),
                (10, b"", b""),
                (15, b"empty", b"x"),
                (0, b"empty", b""),
                (4, b"empty", b""),
                (4, b"empty", b""),
                (0, b"empty", b""),
                (10, b"", b""),
            ];
            let mut bytes = Vec::new();
            for (i, (op, key, value)) in requests.iter().enumerate() {
                bytes.extend(request(*op, key, value, i as u32 + 1));
            }
            s.write_all(&bytes).unwrap();
            for (id, op, status) in [
                (1, 0, 1),
                (2, 1, 0),
                (3, 0, 0),
                (4, 1, 0),
                (5, 2, 2),
                (6, 3, 1),
                (7, 14, 5),
                (8, 1, 3),
                (9, 0, 0),
                (11, 9, 0),
                (12, 10, 0),
                (13, 15, 0),
                (14, 0, 0),
                (15, 4, 0),
                (16, 4, 1),
                (17, 0, 1),
                (18, 10, 0),
            ] {
                let body = response(s, op, status, id);
                match id {
                    3 | 11 => assert!(body.is_empty()),
                    9 => assert!(body == large),
                    14 => assert_eq!(body, b"x"),
                    _ => {}
                }
            }
        }
        "limit32" | "overflow33" => {
            let n = if case == "limit32" { 32 } else { 33 };
            let bytes: Vec<_> = (0..n).flat_map(|i| request(10, b"", b"", i)).collect();
            s.write_all(&bytes).unwrap();
            for i in 0..n {
                response(s, 10, 0, i);
            }
        }
        "version" => {
            s.write_all(&request(11, b"", b"", 1)).unwrap();
            let version = response(s, 11, 0, 1);
            assert!(version.starts_with(b"1.6."));
            fs::write(
                PathBuf::from(std::env::var_os("GEWY_MC_DIR").unwrap()).join("version"),
                version,
            )
            .unwrap();
        }
        "preexisting" => noop(s),
        _ => panic!("unknown case"),
    }
}

fn counters(s: &mut TcpStream) {
    s.write_all(&request(1, b"mc-text", b"not a number", 0))
        .unwrap();
    response(s, 1, 0, 0);
    for (id, (op, key, delta, expiry, status, expected)) in [
        (5, b"mc-counter".as_slice(), 3u64, 0u32, 0, Some(17u64)),
        (5, b"mc-counter", 3, u32::MAX, 0, Some(20)),
        (6, b"mc-counter", 25, u32::MAX, 0, Some(0)),
        (6, b"mc-missing", 1, u32::MAX, 1, None),
        (5, b"mc-text", 1, u32::MAX, 6, None),
    ]
    .into_iter()
    .enumerate()
    {
        let id = id as u32 + 1;
        s.write_all(&arithmetic(op, key, delta, expiry, id))
            .unwrap();
        let body = response(s, op, status, id);
        if let Some(expected) = expected {
            assert_eq!(body, expected.to_be_bytes());
        }
    }
    noop(s);
}

fn arithmetic(op: u8, key: &[u8], delta: u64, expiry: u32, id: u32) -> Vec<u8> {
    let mut extras = Vec::from(delta.to_be_bytes());
    extras.extend(17u64.to_be_bytes());
    extras.extend(expiry.to_be_bytes());
    with_extras(op, key, &extras, &[], id)
}

fn quiet_counters(s: &mut TcpStream) {
    const INCRQ: u8 = 0x15;
    const DECRQ: u8 = 0x16;
    let key = b"quiet-count";
    let mut pipeline = request(1, key, b"40", 1);
    pipeline.extend(request(1, b"quiet-text", b"not a number", 2));
    // More silent successes than the observer's entire 32-reply capacity.
    for i in 0..20 {
        pipeline.extend(arithmetic(INCRQ, key, 3, u32::MAX, 3 + 2 * i));
        pipeline.extend(arithmetic(DECRQ, key, 1, u32::MAX, 4 + 2 * i));
    }
    pipeline.extend(arithmetic(INCRQ, b"quiet-missing", 1, u32::MAX, 43));
    pipeline.extend(arithmetic(DECRQ, b"quiet-text", 1, u32::MAX, 44));
    pipeline.extend(request(10, b"", b"", 45));
    pipeline.extend(request(0, key, b"", 46));
    s.write_all(&pipeline).unwrap();
    for (op, status, id) in [
        (1, 0, 1),
        (1, 0, 2),
        (INCRQ, 1, 43),
        (DECRQ, 6, 44),
        (10, 0, 45),
    ] {
        response(s, op, status, id);
    }
    assert_eq!(response(s, 0, 0, 46), b"80");
}
fn quiet_mutations(s: &mut TcpStream) {
    let mut pipeline = Vec::new();
    // Forty successful requests should not spend a single slot in the 32-reply map.
    for i in 0..10 {
        for (j, (op, value)) in [
            (SETQ, b"s".as_slice()),
            (REPLACEQ, b"r"),
            (DELETEQ, b""),
            (ADDQ, b"a"),
        ]
        .into_iter()
        .enumerate()
        {
            pipeline.extend(request(op, b"quiet-cycle", value, 4 * i + j as u32 + 1));
        }
    }
    let oversized = vec![0; 1024 * 1024 + 4096];
    let a = b"quiet-kept".as_slice();
    let b = b"quiet-removed".as_slice();
    let commands: &[(u8, &[u8], &[u8])] = &[
        (SETQ, a, b"\0s"),
        (ADDQ, b, b"add"),
        (0, b, b""),
        (ADDQ, a, b"wrong"),
        (REPLACEQ, b, b"after\xff"),
        (0, b, b""),
        (DELETEQ, b, b""),
        (REPLACEQ, b, b"wrong"),
        (DELETEQ, b, b""),
        (SETQ, b"quiet-oversized", &oversized),
        (10, b"", b""),
        (0, a, b""),
        (0, b, b""),
    ];
    for (i, &(op, key, value)) in commands.iter().enumerate() {
        pipeline.extend(request(op, key, value, 41 + i as u32));
    }
    s.write_all(&pipeline).unwrap();
    assert_eq!(response(s, 0, 0, 43), b"add");
    response(s, ADDQ, 2, 44);
    assert_eq!(response(s, 0, 0, 46), b"after\xff");
    response(s, REPLACEQ, 1, 48);
    response(s, DELETEQ, 1, 49);
    response(s, SETQ, 3, 50);
    response(s, 10, 0, 51);
    assert_eq!(response(s, 0, 0, 52), b"\0s");
    response(s, 0, 1, 53);
}

pub(super) fn expected_mixed() -> Vec<Value> {
    let event = |op, status, result| json!({"operation":op,"status":status,"result":result});
    let hit = |op, n| json!({"operation":op,"status":0,"result":"hit","value_bytes":n});
    vec![
        event("get", 1, "miss"),
        event("set", 0, "stored"),
        hit("get", 0),
        event("set", 0, "stored"),
        event("add", 2, "key_exists"),
        event("replace", 1, "not_found"),
        event("append", 5, "not_stored"),
        event("set", 3, "too_large"),
        hit("get", LARGE),
        hit("getq", 0),
        event("noop", 0, "ok"),
        event("prepend", 0, "stored"),
        hit("get", 1),
        event("delete", 0, "deleted"),
        event("delete", 1, "not_found"),
        event("get", 1, "miss"),
        event("noop", 0, "ok"),
    ]
}
