//! Header-only evidence. No tunnels, secrets or encrypted bodies.
use crate::control_fixture::{byte, check, edit};
use crate::package_fixture::Entry;
use crate::support::tunnel::{ipsec_packet_fact, wireguard};
use gewyvern::ledger::PacketDir::{Egress, Ingress};

#[test]
fn ipsec_separates_native_esp_and_ah_and_excludes_protocol_numbers_alone() {
    let esp = Entry::new("ipsec", "esp", 0);
    let ah = Entry::new("ipsec", "ah", 0);
    let packet = ipsec_packet_fact(3, Egress, 50);
    let header = ipsec_packet_fact(3, Ingress, 51);
    check(&esp, &[], &[], None);
    check(&ah, &[], &[], None);
    check(
        &esp,
        std::slice::from_ref(&packet),
        &["send_esp_packet"],
        Some("ipsec_esp"),
    );
    check(
        &ah,
        std::slice::from_ref(&header),
        &["receive_ah_packet"],
        Some("ipsec_ah"),
    );
    check(&ah, std::slice::from_ref(&packet), &[], None);
    check(&esp, std::slice::from_ref(&header), &[], None);
    for bad in [
        edit(packet.clone(), |p| p.payload_bytes.clear()),
        edit(packet.clone(), |p| p.tot_len = 28),
        edit(packet.clone(), |p| p.tot_len -= 1),
        edit(packet.clone(), |p| p.remote_port = Some(4500)),
        edit(packet.clone(), |p| p.l4_proto = 17),
        edit(packet.clone(), |p| p.payload_prefix4 = Some(0)),
        byte(&packet, 2, 0),
        edit(packet, |p| {
            p.payload_bytes.remove(&7);
        }),
    ] {
        check(&esp, &[bad], &[], None);
    }
    for bad in [
        byte(&header, 1, 1),
        byte(&header, 1, 18),
        byte(&header, 2, 1),
        byte(&header, 6, 0),
        edit(header, |p| {
            p.payload_bytes.remove(&11);
        }),
    ] {
        check(&ah, &[bad], &[], None);
    }
}

#[test]
fn ipsec_ah_uses_word_units_and_ipv6_alignment_without_requiring_inner_data() {
    let entry = Entry::new("ipsec", "ah", 0);
    let v4 = edit(ipsec_packet_fact(3, Egress, 51), |p| p.tot_len = 40);
    let v4 = byte(&v4, 1, 3);
    check(
        &entry,
        std::slice::from_ref(&v4),
        &["send_ah_packet"],
        Some("ipsec_ah"),
    );
    let v6 = edit(v4, |p| {
        p.l3_proto = 0x86dd;
        p.tot_len = 64;
    });
    check(&entry, std::slice::from_ref(&v6), &[], None);
    check(
        &entry,
        &[byte(&v6, 1, 4)],
        &["send_ah_packet"],
        Some("ipsec_ah"),
    );
    check(&entry, &[byte(&v6, 1, 6)], &[], None);
}

#[test]
fn wireguard_pairs_receiver_not_sender_and_keeps_mismatches_visible() {
    for (name, ty, phase, op) in [
        ("handshake", 2, "receive_response", "wireguard_handshake"),
        ("cookie", 3, "receive_cookie_reply", "wireguard_cookie"),
    ] {
        let entry = Entry::new("wireguard", name, 51820);
        // The responder's own sender index is 0x1234 even on the wrong response.
        let send = wireguard(3, 42, Egress, 1, 0x1234);
        let other = wireguard(4, 42, Ingress, ty, 0x01001234);
        let reply = wireguard(5, 42, Ingress, ty, 0x1234);
        check(&entry, &[], &[], None);
        check(
            &entry,
            std::slice::from_ref(&send),
            &["send_initiation"],
            None,
        );
        check(&entry, std::slice::from_ref(&reply), &[phase], None);
        for unmatched in [
            other.clone(),
            edit(reply.clone(), |p| p.local_port = Some(53001)),
            edit(reply.clone(), |p| p.sk_cookie = Some(44)),
            edit(reply.clone(), |p| p.netns += 1),
        ] {
            check(
                &entry,
                &[send.clone(), unmatched],
                &["send_initiation", phase],
                None,
            );
        }
        check(
            &entry,
            &[send.clone(), other, reply.clone()],
            &["send_initiation", phase, phase],
            Some(op),
        );
        check(
            &entry,
            &[
                send.clone(),
                wireguard(4, 42, Egress, 1, 0x1234),
                reply.clone(),
            ],
            &["send_initiation", "send_initiation", phase],
            Some(op),
        );
        check(
            &entry,
            &[
                wireguard(3, 42, Ingress, ty, 1),
                wireguard(4, 42, Egress, 1, 1),
            ],
            &[phase, "send_initiation"],
            None,
        );
        for malformed in [
            byte(&send, 2, 1),
            byte(&reply, 3, 1),
            edit(reply.clone(), |p| p.tot_len -= 1),
            edit(send.clone(), |p| p.tot_len += 1),
            edit(reply.clone(), |p| {
                p.payload_bytes.pop_last();
            }),
            edit(send.clone(), |p| p.remote_port = Some(1100)),
            edit(send.clone(), |p| p.l4_proto = 6),
            wireguard(4, 42, Ingress, 5 - ty, 0x1234),
        ] {
            check(&entry, &[malformed], &[], None);
        }
    }
}

#[test]
fn wireguard_transport_checks_counter_and_tag_room_and_includes_empty_keepalives() {
    let entry = Entry::new("wireguard", "transport", 51820);
    let msg = wireguard(3, 42, Ingress, 4, 1);
    check(&entry, &[], &[], None);
    check(
        &entry,
        std::slice::from_ref(&msg),
        &["receive_transport_data"],
        Some("wireguard_transport"),
    );
    let keepalive = edit(wireguard(3, 42, Egress, 4, 1), |p| p.tot_len = 28 + 32);
    check(
        &entry,
        &[keepalive],
        &["send_transport_data"],
        Some("wireguard_transport"),
    );
    for bad in [
        edit(msg.clone(), |p| p.tot_len = 28 + 16),
        edit(msg.clone(), |p| p.tot_len = 28 + 33),
        byte(&msg, 1, 1),
        edit(msg, |p| {
            p.payload_bytes.remove(&15);
        }),
    ] {
        check(&entry, &[bad], &[], None);
    }
}
