use super::*;

fn body(tag: u8) -> Vec<u8> {
    [tag, 0, 0xff, 0x62, 2, 0xbe, 0xef]
        .into_iter()
        .cycle()
        .take(96 * 1024)
        .collect()
}
fn observed_id(phase: &str, dup: bool) -> u16 {
    let rows: Vec<Value> =
        serde_json::from_slice(&fs::read(out().join(phase).join("client.json")).unwrap()).unwrap();
    let ids: Vec<_> = rows
        .iter()
        .flat_map(|r| r["events"].as_array().unwrap())
        .filter(|e| e["type"] == "publish" && e["dup"] == dup)
        .map(|e| u16::try_from(e["packet_id"].as_u64().unwrap()).unwrap())
        .collect();
    assert_eq!(ids.len(), 1);
    ids[0]
}
fn complete(sub: &mut Wire, id: u16) {
    sub.send(0x50, &id.to_be_bytes());
    sub.expect(
        0x62,
        &id.to_be_bytes(),
        json!({"type":"pubrel","packet_id":id}),
    );
    sub.send(0x70, &id.to_be_bytes());
}
fn publisher() -> Wire {
    let mut p = Wire::open();
    p.connect(b"cut-publisher", true, false, 0);
    p
}
pub(super) fn phase(case: &str) -> Vec<Value> {
    let mut sub = Wire::open();
    sub.connect(ID, false, case != "cut-seed", 0);
    if case == "cut-seed" {
        sub.subscribe();
        let mut p = publisher();
        p.publish(TOPIC, 2, 10, &body(b'A'));
        sub.delivery(2, false, &body(b'A')).unwrap();
        let row = sub.finish(false); // Keep A inflight; max_inflight_messages=1 queues B.
        p.publish(TOPIC, 2, 20, &body(b'B'));
        return vec![row, p.finish(true)];
    }
    if case != "cut-drained" {
        let (first, second, prior) = match case {
            "cut-advance" | "cut-old" => (b'A', b'B', "cut-seed"),
            "cut-candidate" => (b'B', b'C', "cut-advance"),
            _ => unreachable!(),
        };
        let id = sub.delivery(2, true, &body(first)).unwrap();
        assert_eq!(id, observed_id(prior, false));
        complete(&mut sub, id);
        let next = sub.delivery(2, false, &body(second)).unwrap();
        if case == "cut-advance" {
            let row = sub.finish(false); // Now B is inflight; only the new state contains C.
            let mut p = publisher();
            p.publish(TOPIC, 2, 30, &body(b'C'));
            return vec![row, p.finish(true)];
        }
        complete(&mut sub, next);
    }
    sub.ping(); // No unexpected third PUBLISH before PINGRESP or clean EOF.
    vec![sub.finish(true)]
}
