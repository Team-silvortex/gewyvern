use super::*;
#[path = "mqtt_checkpoint_wire.rs"]
mod cut;

fn pending_id() -> u16 {
    let previous: Value =
        serde_json::from_slice(&fs::read(out().join("persist-first/client.json")).unwrap())
            .unwrap();
    let publish = previous[0]["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "publish" && e["qos"] == 2)
        .unwrap();
    u16::try_from(publish["packet_id"].as_u64().unwrap()).unwrap()
}

pub(super) fn phase(case: &str) -> Vec<Value> {
    if case.starts_with("cut-") {
        return cut::phase(case);
    }
    let first = b"\xff\0\x50\x02\x12\x34\r\n";
    let second: Vec<u8> = b"\0\xff\x62\x02\xbe\xef\x70\x02\xbe\xef"
        .iter()
        .copied()
        .cycle()
        .take(96 * 1024)
        .collect();
    let mut sub = Wire::open();
    sub.connect(
        ID,
        false,
        !matches!(case, "persist-seed" | "persist-empty"),
        0,
    );
    match case {
        "persist-seed" => {
            sub.subscribe();
            let seed = sub.finish(true);
            let mut publisher = Wire::open();
            publisher.connect(b"gewy-publisher", true, false, 0);
            publisher.publish(TOPIC, 1, 0x1234, first);
            publisher.publish(TOPIC, 2, 0xbeef, &second);
            return vec![seed, publisher.finish(true)];
        }
        "persist-first" => {
            let done = sub.delivery(1, false, first).unwrap();
            sub.send(0x40, &done.to_be_bytes());
            let pending = sub.delivery(2, false, &second).unwrap();
            assert_ne!(done, pending);
            // A PINGRESP orders the PUBACK before shutdown, without acknowledging QoS 2.
            sub.ping();
            return vec![sub.finish(false)];
        }
        "persist-retry" => {
            let id = pending_id();
            assert_eq!(sub.delivery(2, true, &second), Some(id));
            sub.send(0x50, &id.to_be_bytes());
            sub.expect(
                0x62,
                &id.to_be_bytes(),
                json!({"type":"pubrel","packet_id":id}),
            );
            return vec![sub.finish(false)]; // No PUBCOMP before this restart.
        }
        "persist-release" | "persist-release-replay" => {
            let id = pending_id();
            sub.expect(
                0x62,
                &id.to_be_bytes(),
                json!({"type":"pubrel","packet_id":id}),
            );
            sub.send(0x70, &id.to_be_bytes());
        }
        "persist-drained" | "persist-empty" => {}
        _ => unreachable!(),
    }
    // Any replay queued ahead of PINGRESP or DISCONNECT/EOF fails the oracle.
    sub.ping();
    vec![sub.finish(true)]
}
