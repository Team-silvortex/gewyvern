use super::*;

const STAT: u8 = 0x10;
const VERSION: u8 = 0x0b;

fn read_series(s: &mut TcpStream, id: u32, marker: &[u8]) -> usize {
    let mut saw_marker = false;
    for n in 0..=4096 {
        let (header, body) = response_frame(s, STAT, 0, id);
        assert_eq!(header[4], 0);
        let len = u16::from_be_bytes([header[2], header[3]]) as usize;
        if len == 0 {
            assert!(body.is_empty());
            assert!(marker.is_empty() || saw_marker);
            return n;
        }
        let (name, value) = body.split_at(len);
        saw_marker |= name == marker && !value.is_empty();
    }
    panic!("missing STAT terminator");
}

pub(super) fn traffic(s: &mut TcpStream) {
    // The first case on a fresh daemon: no slab has any items yet.
    let mut pipeline = request(STAT, b"items", &[], 1);
    pipeline.extend(request(STAT, &[], &[], 2));
    pipeline.extend(request(STAT, b"settings", &[], 3));
    pipeline.extend(request(VERSION, &[], &[], 4));
    pipeline.extend(request(STAT, b"unknown-private-stat", &[], 5));
    pipeline.extend(request(10, &[], &[], 6));
    pipeline.extend(request(1, b"private-stat-key", b"\x81\x10\0", 7));
    pipeline.extend(request(0, b"private-stat-key", &[], 8));
    s.write_all(&pipeline).unwrap();
    assert_eq!(read_series(s, 1, b""), 0);
    let general = read_series(s, 2, b"curr_connections");
    let settings = read_series(s, 3, b"maxconns");
    assert!(general > 32 && settings > 32);
    assert!(response(s, VERSION, 0, 4).starts_with(b"1.6."));
    response(s, STAT, 1, 5);
    response(s, 10, 0, 6);
    response(s, 1, 0, 7);
    assert_eq!(response(s, 0, 0, 8), b"\x81\x10\0");
    let dir = PathBuf::from(std::env::var_os("GEWY_MC_DIR").unwrap());
    fs::write(
        dir.join("client-counts.json"),
        json!([0, general, settings]).to_string(),
    )
    .unwrap();
}

pub(in super::super) fn events(dir: &Path) -> Vec<Value> {
    let counts: [usize; 3] =
        serde_json::from_slice(&fs::read(dir.join("client-counts.json")).unwrap()).unwrap();
    let mut events = counts
        .map(|n| json!({"operation":"stat","status":0,"result":"complete","entries":n}))
        .to_vec();
    events.extend([
        json!({"operation":"version","status":0,"result":"ok"}),
        json!({"operation":"stat","status":1,"result":"not_found"}),
        json!({"operation":"noop","status":0,"result":"ok"}),
        json!({"operation":"set","status":0,"result":"stored"}),
        json!({"operation":"get","status":0,"result":"hit","value_bytes":3}),
    ]);
    events
}
