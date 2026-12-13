use crate::package_fixture::Entry;
use gewyvern::ledger::PacketDir::{Egress, Ingress};
use gewyvern::protocol_profiles::protocol_entries;

#[test]
fn connection_and_route_alone_never_qualify_an_entry() {
    for (family, port) in [("kafka", 9092), ("amqp", 5672), ("zookeeper", 2181)] {
        for name in protocol_entries(family).unwrap() {
            Entry::new(family, &name, port).check(&[], &[], false);
        }
    }
}

#[test]
fn kafka_requires_both_outbound_api_key_bytes() {
    for (name, key, phase) in [
        ("metadata", 3, "send_metadata_request"),
        ("api-versions", 18, "send_api_versions_request"),
        ("produce", 0, "send_produce_request"),
        ("fetch", 1, "send_fetch_request"),
    ] {
        let entry = Entry::new("kafka", name, 9092);
        let request = [0, 0, 0, 10, 0, key, 0, 0];
        entry.check(&[(Egress, &request)], &[phase], true);
        entry.check(&[(Ingress, &request)], &["receive_broker_data"], false);
        entry.check(&[(Egress, &request[..5])], &[], false);
        let mut wrong = request;
        wrong[4] = 1;
        entry.check(&[(Egress, &wrong)], &[], false);
        Entry::new("kafka", name, 9093).check(&[(Egress, &request)], &[], false);
    }
}

fn method(class: u8, id: u8) -> [u8; 11] {
    [1, 0, 0, 0, 0, 0, 4, 0, class, 0, id]
}

#[test]
fn amqp_method_ids_are_scoped_to_their_class_and_direction() {
    for (name, send, recv, sent, received) in [
        ("publish", 40, 80, "send_publish", "receive_ack"),
        ("consume", 20, 60, "send_consume", "receive_deliver"),
    ] {
        let entry = Entry::new("amqp", name, 5672);
        let request = method(60, send);
        let response = method(60, recv);
        entry.check(
            &[(Egress, &request), (Ingress, &response)],
            &[sent, received],
            true,
        );
        entry.check(
            &[(Ingress, &response), (Egress, &request)],
            &[received, sent],
            false,
        );
        // An early reply must not consume the matching phase for a later pair.
        entry.check(
            &[
                (Ingress, &response),
                (Egress, &request),
                (Ingress, &response),
            ],
            &[received, sent, received],
            true,
        );
        entry.check(&[(Egress, &request)], &[sent], false);
        entry.check(&[(Ingress, &response)], &[received], false);
        entry.check(
            &[(Egress, &method(10, send)), (Ingress, &method(10, recv))],
            &[],
            false,
        );
        let mut wrong = request;
        wrong[9] = 1;
        entry.check(&[(Egress, &wrong), (Ingress, &response[..10])], &[], false);
        entry.check(&[(Ingress, &request), (Egress, &response)], &[], false);
        Entry::new("amqp", name, 5673).check(
            &[(Egress, &request), (Ingress, &response)],
            &[],
            false,
        );
    }
}

#[test]
fn amqp_negotiation_is_not_a_publish_or_a_denial() {
    let broker_start = method(10, 10);
    let start_ok = method(10, 11);
    let handshake = [
        (Egress, b"AMQP".as_slice()),
        (Ingress, broker_start.as_slice()),
        (Egress, start_ok.as_slice()),
    ];
    let phases = ["send_protocol_header", "receive_start", "send_start_ok"];
    let start = Entry::new("amqp", "start", 5672);
    start.check(&handshake, &phases, true);
    start.check(&handshake[..1], &phases[..1], false);
    let session = Entry::new("amqp", "session", 5672);
    session.check(&handshake, &phases, false);
    let publish = method(60, 40);
    let ack = method(60, 80);
    let mut packets = handshake.to_vec();
    packets.extend([(Egress, publish.as_slice()), (Ingress, ack.as_slice())]);
    session.check(
        &packets,
        &[&phases[..], &["send_publish", "receive_ack"]].concat(),
        true,
    );
    session.check(&packets[3..], &["send_publish", "receive_ack"], false);
    let denial = Entry::new("amqp", "auth-denied", 5672);
    for code in [200_u16, 403, 404] {
        let mut close = method(10, 50).to_vec();
        close[6] = 6;
        close.extend(code.to_be_bytes());
        let mut packets = handshake.to_vec();
        packets.push((Ingress, &close));
        let mut expected = phases.to_vec();
        if code == 403 {
            expected.push("receive_connection_close");
        }
        denial.check(&packets, &expected, code == 403);
        denial.check(&packets[3..], &expected[3..], false);
    }
}

fn zk_request(opcode: u32) -> [u8; 12] {
    let mut bytes = [0; 12];
    bytes[3] = 8;
    bytes[7] = 1;
    bytes[8..].copy_from_slice(&opcode.to_be_bytes());
    bytes
}

fn zk_reply(xid: i32, error: i32) -> [u8; 20] {
    let mut bytes = [0; 20];
    bytes[3] = 16;
    bytes[4..8].copy_from_slice(&xid.to_be_bytes());
    bytes[16..].copy_from_slice(&error.to_be_bytes());
    bytes
}

#[test]
fn zookeeper_read_write_and_watch_are_not_interchangeable() {
    let read = Entry::new("zookeeper", "read", 2181);
    let write = Entry::new("zookeeper", "write", 2181);
    let watch = Entry::new("zookeeper", "watch", 2181);
    for (entry, phase, keys) in [
        (&read, "send_read", [3, 4, 8]),
        (&write, "send_write", [1, 2, 5]),
        (&watch, "register_watch", [101, 105, 106]),
    ] {
        for key in keys {
            let request = zk_request(key);
            entry.check(&[(Egress, &request)], &[phase], true);
            entry.check(&[(Egress, &request[..11])], &[], false);
            entry.check(&[(Egress, &zk_request(256 + key))], &[], false);
            entry.check(&[(Ingress, &request)], &[], false);
        }
    }
    read.check(&[(Egress, &zk_request(12))], &["send_read"], true);
    read.check(&[(Egress, &zk_request(5))], &[], false);
    write.check(&[(Egress, &zk_request(4))], &[], false);
    for entry in [&read, &write] {
        entry.check(
            &[(Ingress, &zk_reply(1, 0))],
            &["receive_ensemble_data"],
            false,
        );
    }
    watch.check(&[(Egress, &zk_request(4))], &[], false);
    watch.check(&[(Ingress, &zk_reply(1, 0))], &[], false);
    watch.check(&[(Ingress, &zk_reply(-1, 0))], &[], false);
    let mut notification = zk_reply(-1, 0).to_vec();
    notification[3] = 29;
    notification.extend(1_i32.to_be_bytes());
    watch.check(&[(Ingress, &notification)], &["watch_event"], true);
    notification[19] = 1;
    watch.check(&[(Ingress, &notification)], &[], false);
}

#[test]
fn zookeeper_success_and_unrelated_errors_are_not_denials() {
    let denial = Entry::new("zookeeper", "auth-denied", 2181);
    for code in [-102, -115] {
        let reply = zk_reply(7, code);
        denial.check(&[(Ingress, &reply)], &["receive_denial"], true);
        denial.check(&[(Ingress, &reply[..19])], &[], false);
        denial.check(&[(Egress, &reply)], &[], false);
        Entry::new("zookeeper", "auth-denied", 2182).check(&[(Ingress, &reply)], &[], false);
    }
    for code in [0, -101, -103, 0x9a, 0x8d] {
        denial.check(&[(Ingress, &zk_reply(7, code))], &[], false);
    }
}

#[test]
fn zookeeper_connect_requires_ordered_connect_shapes() {
    let entry = Entry::new("zookeeper", "connect", 2181);
    let mut request = [0; 32];
    let mut reply = [0; 24];
    request[31] = 16;
    reply[23] = 16;
    for extra in [0, 1] {
        request[3] = 44 + extra;
        reply[3] = 36 + extra;
        entry.check(
            &[(Egress, &request), (Ingress, &reply)],
            &["send_connect", "receive_connect"],
            true,
        );
        entry.check(
            &[(Ingress, &reply), (Egress, &request)],
            &["receive_connect", "send_connect"],
            false,
        );
    }
    entry.check(
        &[(Egress, &request[..31]), (Ingress, &reply[..23])],
        &[],
        false,
    );
    entry.check(
        &[(Egress, &zk_request(4)), (Ingress, &zk_reply(1, 0))],
        &[],
        false,
    );
}
