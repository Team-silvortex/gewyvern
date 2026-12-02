use super::*;

const GETK: u8 = 0x0c;
const GETKQ: u8 = 0x0d;

fn hit(s: &mut TcpStream, op: u8, id: u32, key: &[u8], value: &[u8]) {
    let (h, body) = response_frame(s, op, 0, id);
    assert_eq!(usize::from(u16::from_be_bytes([h[2], h[3]])), key.len());
    assert_eq!(h[4], 4);
    assert_eq!(body.len(), 4 + key.len() + value.len());
    assert_eq!(&body[..4], &FLAGS);
    assert_eq!(&body[4..4 + key.len()], key);
    assert!(&body[4 + key.len()..] == value);
}

pub(super) fn traffic(s: &mut TcpStream) {
    let long: Vec<u8> = b"PRIVATE_GETK_KEY"
        .iter()
        .copied()
        .cycle()
        .take(250)
        .collect();
    let empty = b"gk-empty";
    let missing = b"PRIVATE_GETK_MISSING";
    let value: Vec<u8> = b"\x81\x0c\0PRIVATE_GETK_VALUE\xff"
        .iter()
        .copied()
        .cycle()
        .take(LARGE)
        .collect();
    let mut pipeline = request(1, &long, &value, 1);
    pipeline.extend(request(1, empty, b"", 2));
    for id in 3..=42 {
        pipeline.extend(request(GETKQ, missing, b"", id));
    }
    let tail: &[(u8, &[u8])] = &[
        (GETK, &long),
        (GETKQ, empty),
        (GETK, missing),
        (GETKQ, missing),
        (GETKQ, &long),
        (GETK, empty),
        (10, b""),
        (0, empty),
        (0, missing),
    ];
    for (i, &(op, key)) in tail.iter().enumerate() {
        pipeline.extend(request(op, key, b"", 43 + i as u32));
    }
    s.write_all(&pipeline).unwrap();
    response(s, 1, 0, 1);
    response(s, 1, 0, 2);
    hit(s, GETK, 43, &long, &value);
    hit(s, GETKQ, 44, empty, b"");
    let (header, echo) = response_frame(s, GETK, 1, 45);
    assert_eq!(header[4], 0);
    assert_eq!(
        usize::from(u16::from_be_bytes([header[2], header[3]])),
        missing.len()
    );
    assert_eq!(echo, missing);
    hit(s, GETKQ, 47, &long, &value);
    hit(s, GETK, 48, empty, b"");
    response(s, 10, 0, 49);
    assert!(response(s, 0, 0, 50).is_empty());
    response(s, 0, 1, 51);
}

pub(in super::super) fn events() -> Vec<Value> {
    let stored = json!({"operation":"set","result":"stored","status":0});
    let hit = |op, key, value| json!({"operation":op,"result":"hit","status":0,"key_bytes":key,"value_bytes":value});
    vec![
        stored.clone(),
        stored,
        hit("getk", 250, LARGE),
        hit("getkq", 8, 0),
        json!({"operation":"getk","result":"miss","status":1}),
        hit("getkq", 250, LARGE),
        hit("getk", 8, 0),
        json!({"operation":"noop","result":"ok","status":0}),
        json!({"operation":"get","result":"hit","status":0,"value_bytes":0}),
        json!({"operation":"get","result":"miss","status":1}),
    ]
}
