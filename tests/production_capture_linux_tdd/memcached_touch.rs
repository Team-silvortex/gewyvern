use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const TOUCH: u8 = 0x1c;
pub(super) const GAT: u8 = 0x1d;
pub(super) const GATQ: u8 = 0x1e;
const ITEMS: [(&[u8], &[u8]); 5] = [
    (b"PRIVATE_TTL_control", b"control"),
    (b"PRIVATE_TTL_touch", b"touch"),
    (b"PRIVATE_TTL_gat", b""),
    (b"PRIVATE_TTL_gatq", b"\0\xff\x81\x1c"),
    (b"PRIVATE_TTL_permanent", b"alive"),
];

fn now() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap()
}

fn read_after(expiry: u32) -> u32 {
    // The private daemon shares the host clock, but advances its cache clock in seconds.
    std::thread::sleep(Duration::from_secs(u64::from(expiry) + 2).saturating_sub(now()));
    now().as_secs().try_into().unwrap()
}

pub(super) fn traffic(s: &mut TcpStream) {
    let original = u32::try_from(now().as_secs()).unwrap() + 4;
    let renewed = original + 6;
    for (i, &(key, value)) in ITEMS.iter().enumerate() {
        let expiry = if i == 4 { 0 } else { original };
        let extras = [FLAGS, expiry.to_be_bytes()].concat();
        s.write_all(&with_extras(1, key, &extras, value, i as u32))
            .unwrap();
        response(s, 1, 0, i as u32);
    }
    s.write_all(&request(0, ITEMS[0].0, &[], 5)).unwrap();
    assert_eq!(response(s, 0, 0, 5), ITEMS[0].1);

    let cmd = |op, key: &[u8], id| with_extras(op, key, &renewed.to_be_bytes(), &[], id);
    let absent = b"PRIVATE_TTL_absent";
    let mut pipeline = cmd(TOUCH, ITEMS[1].0, 6);
    pipeline.extend(cmd(GAT, ITEMS[2].0, 7));
    for id in 8..48 {
        pipeline.extend(cmd(GATQ, absent, id));
    }
    pipeline.extend(cmd(GATQ, ITEMS[3].0, 48));
    pipeline.extend(cmd(TOUCH, absent, 49));
    pipeline.extend(cmd(GAT, absent, 50));
    pipeline.extend(request(10, &[], &[], 51));
    s.write_all(&pipeline).unwrap();
    assert!(response(s, TOUCH, 0, 6).is_empty());
    assert_eq!(response(s, GAT, 0, 7), ITEMS[2].1);
    assert_eq!(response(s, GATQ, 0, 48), ITEMS[3].1);
    response(s, TOUCH, 1, 49);
    response(s, GAT, 1, 50);
    response(s, 10, 0, 51);

    let first = read_after(original);
    assert!(
        (original..renewed).contains(&first),
        "missed the renewal verification window"
    );
    for (i, &(key, value)) in ITEMS[..4].iter().enumerate() {
        let id = 52 + i as u32;
        s.write_all(&request(0, key, &[], id)).unwrap();
        let body = response(s, 0, u16::from(i == 0), id);
        if i != 0 {
            assert_eq!(body, value);
        }
    }

    let last = read_after(renewed);
    assert!(last >= renewed);
    for (i, &(key, value)) in ITEMS[1..].iter().enumerate() {
        let id = 56 + i as u32;
        s.write_all(&request(0, key, &[], id)).unwrap();
        let body = response(s, 0, u16::from(i < 3), id);
        if i == 3 {
            assert_eq!(body, value);
        }
    }
    let dir = PathBuf::from(std::env::var_os("GEWY_MC_DIR").unwrap());
    fs::write(
        dir.join("client-clock.json"),
        json!({
            "original_expiry":original, "renewed_expiry":renewed,
            "first_readback":first, "second_readback":last
        })
        .to_string(),
    )
    .unwrap();
}

pub(in super::super) fn events() -> Vec<Value> {
    let event = |op, status, result| json!({"operation":op,"status":status,"result":result});
    let hit = |op, n| json!({"operation":op,"status":0,"result":"hit","value_bytes":n});
    let mut events = vec![event("set", 0, "stored"); 5];
    events.extend([
        hit("get", 7),
        event("touch", 0, "touched"),
        hit("gat", 0),
        hit("gatq", 4),
        event("touch", 1, "not_found"),
        event("gat", 1, "miss"),
        event("noop", 0, "ok"),
        event("get", 1, "miss"),
        hit("get", 5),
        hit("get", 0),
        hit("get", 4),
        event("get", 1, "miss"),
        event("get", 1, "miss"),
        event("get", 1, "miss"),
        hit("get", 5),
    ]);
    events
}
