//! Prepared packet facts only. No peer, tunnel interface or live capture.
use crate::control_fixture::{byte, check, edit};
use crate::package_fixture::Entry;
use crate::support::tunnel::{
    gre_packet_fact, gtpu_echo, keyed_gre, l2tp_hello, pptp_control_packet, udp,
};
use gewyvern::ledger::PacketDir::{Egress, Ingress};

const REQUEST: &str = "send_echo_request";
const RESPONSE: &str = "receive_echo_response";

#[test]
fn tunnel_session_context_and_legacy_signatures_do_not_make_an_operation() {
    for (family, name, port, sparse) in [
        ("gtpu", "echo", 2152, udp(3, Egress, 2152, &[0x30, 1])),
        ("l2tp", "control", 1701, udp(3, Egress, 1701, &[0xc8])),
        ("l2tp", "session", 1701, udp(3, Egress, 1701, &[0])),
        (
            "pptp",
            "control",
            1723,
            edit(pptp_control_packet(3, 42, Egress), |p| {
                p.payload_bytes.retain(|&i, _| (4..8).contains(&i));
            }),
        ),
        ("pptp", "data", 0, gre_packet_fact(3, Egress, &keyed_gre())),
    ] {
        let entry = Entry::new(family, name, port);
        check(&entry, &[], &[], None);
        check(&entry, &[sparse], &[], None);
    }
}

#[test]
fn gtpu_echo_pairs_sequence_on_one_socket_not_just_the_next_response() {
    let entry = Entry::new("gtpu", "echo", 2152);
    let req = gtpu_echo(3, 42, Egress, 0x1200);
    let late = gtpu_echo(4, 42, Ingress, 0x1300);
    let reply = gtpu_echo(5, 42, Ingress, 0x1200);
    check(&entry, std::slice::from_ref(&req), &[REQUEST], None);
    check(&entry, std::slice::from_ref(&reply), &[RESPONSE], None);
    for other in [
        late.clone(),
        edit(reply.clone(), |p| p.local_port = Some(49153)),
        edit(reply.clone(), |p| {
            p.l3_proto = 0x86dd;
            p.tot_len += 20;
        }),
        edit(reply.clone(), |p| p.netns += 1),
        gtpu_echo(4, 43, Ingress, 0x1200),
    ] {
        check(&entry, &[req.clone(), other], &[REQUEST, RESPONSE], None);
    }
    check(
        &entry,
        &[gtpu_echo(3, 42, Ingress, 0), gtpu_echo(4, 42, Egress, 0)],
        &[RESPONSE, REQUEST],
        None,
    );
    check(
        &entry,
        &[req.clone(), late, reply.clone()],
        &[REQUEST, RESPONSE, RESPONSE],
        Some("gtpu_echo"),
    );
    check(
        &entry,
        &[req, gtpu_echo(4, 42, Egress, 0x1200), reply],
        &[REQUEST, REQUEST, RESPONSE],
        Some("gtpu_echo"),
    );
}

#[test]
fn gtpu_echo_checks_declared_size_teid_sequence_recovery_and_optional_ies() {
    let entry = Entry::new("gtpu", "echo", 2152);
    let req = gtpu_echo(3, 42, Egress, 0);
    let reply = gtpu_echo(4, 42, Ingress, 0);
    let extended = edit(reply.clone(), |p| {
        p.payload_bytes
            .extend((14..).zip([231, 0, 4, 1, 2, 3, 4, 255, 0, 2, 1, 2]));
        p.payload_bytes.insert(3, 18);
        p.tot_len += 12;
    });
    check(
        &entry,
        &[req.clone(), extended.clone()],
        &[REQUEST, RESPONSE],
        Some("gtpu_echo"),
    );
    for bad in [
        byte(&req, 0, 0x30),
        byte(&req, 1, 2),
        byte(&req, 3, 5),
        byte(&req, 7, 1),
        byte(&req, 11, 1),
        byte(&reply, 12, 15),
        byte(&extended, 16, 3),
        byte(&extended, 23, 3),
        edit(req.clone(), |p| {
            p.payload_bytes.remove(&8);
        }),
        edit(req.clone(), |p| p.remote_port = Some(2123)),
        edit(req.clone(), |p| p.local_port = None),
        edit(req.clone(), |p| p.local_port = Some(0)),
        edit(reply.clone(), |p| p.payload_prefix2 = Some(0x3002)),
        edit(reply, |p| {
            p.payload_bytes.retain(|&i, _| i < 12);
            p.payload_bytes.insert(3, 4);
            p.tot_len -= 2;
        }),
    ] {
        check(&entry, &[bad], &[], None);
    }
}

#[test]
fn tunnel_session_control_messages_do_not_accept_truncated_optional_fields() {
    let echo = Entry::new("gtpu", "echo", 2152);
    let req = gtpu_echo(3, 42, Egress, 7);
    let response = |size: u16| {
        edit(gtpu_echo(4, 42, Ingress, 7), |p| {
            p.payload_bytes.insert(3, (size - 8) as u8);
            p.payload_bytes
                .extend((14..).zip([255, 0, (size - 17) as u8]));
            p.payload_bytes.extend((17..size).map(|i| (i, 0)));
            p.tot_len = u32::from(size) + 28;
        })
    };
    check(
        &echo,
        &[req.clone(), response(128)],
        &[REQUEST, RESPONSE],
        Some("gtpu_echo"),
    );
    check(&echo, &[req, response(129)], &[REQUEST], None);

    let control = Entry::new("l2tp", "control", 1701);
    let message = |size: u16| {
        let mut msg = l2tp_hello().to_vec();
        msg[2..4].copy_from_slice(&size.to_be_bytes());
        msg.extend([0, (size - 20) as u8, 0, 1, 0, 1]);
        msg.resize(usize::from(size), 0);
        edit(udp(3, Egress, 1701, &msg), |p| {
            p.payload_bytes = (0..).zip(msg).collect()
        })
    };
    check(
        &control,
        &[message(256)],
        &["send_control_message"],
        Some("l2tp_control"),
    );
    check(&control, &[message(257)], &[], None);
}

#[test]
fn l2tp_control_needs_a_leading_message_type_and_bounded_avps_not_a_zlb() {
    let control = Entry::new("l2tp", "control", 1701);
    let data = Entry::new("l2tp", "session", 1701);
    let packet = |bytes: &[u8]| udp(3, Ingress, 1701, bytes);
    let mut msg = l2tp_hello().to_vec();
    msg.extend([0, 8, 0, 0, 0, 10, 0, 1]);
    msg[3] = 28;
    check(
        &control,
        &[packet(&msg)],
        &["receive_control_message"],
        Some("l2tp_control"),
    );
    check(&data, &[packet(&msg)], &[], None);
    for (i, b) in [
        (0, 0xc0),
        (1, 3),
        (3, 20),
        (5, 0),
        (7, 1),
        (12, 0),
        (13, 6),
        (15, 1),
        (17, 1),
        (19, 5),
        (21, 9),
        (21, 0),
        (25, 0),
    ] {
        let mut bad = msg.clone();
        bad[i] = b;
        check(&control, &[packet(&bad)], &[], None);
    }
    msg[3] = 12;
    check(&control, &[packet(&msg[..12])], &[], None);
    check(&control, &[udp(3, Egress, 1702, &l2tp_hello())], &[], None);
}

#[test]
fn l2tp_session_locates_ppp_after_optional_length_sequence_and_padding() {
    let data = Entry::new("l2tp", "session", 1701);
    let control = Entry::new("l2tp", "control", 1701);
    let packet = |bytes: &[u8]| udp(3, Egress, 1701, bytes);
    let msg = [
        0x4b, 2, 0, 21, 0, 1, 0, 2, 0, 3, 0, 4, 0, 2, 0, 0, 0xff, 3, 0, 0x21, 0x45,
    ];
    check(
        &data,
        &[packet(&msg)],
        &["send_session_packet"],
        Some("l2tp_session"),
    );
    check(&control, &[packet(&msg)], &[], None);
    check(
        &data,
        &[udp(3, Ingress, 1701, &[0, 2, 0, 1, 0, 2, 0x21, 0x45])],
        &["receive_session_packet"],
        Some("l2tp_session"),
    );
    for (i, b) in [
        (0, 0xcb),
        (1, 1),
        (3, 22),
        (5, 0),
        (7, 0),
        (13, 7),
        (19, 0x20),
    ] {
        let mut bad = msg;
        bad[i] = b;
        check(&data, &[packet(&bad)], &[], None);
    }
    check(&data, &[packet(&[0, 2, 0, 1, 0, 2])], &[], None);
}

#[test]
fn pptp_control_requires_a_known_leading_header_and_room_for_the_frame() {
    let entry = Entry::new("pptp", "control", 1723);
    let state = crate::support::tcp_state_fact_with_ports(3, 42, 2, 1, 50179, 1723);
    let context = check(&entry, &[state], &[], None);
    assert!(
        context
            .program_flows
            .iter()
            .flat_map(|f| &f.stages)
            .any(|stage| stage.phase.as_deref() == Some("connect_control_channel"))
    );
    let req = pptp_control_packet(3, 42, Egress);
    let reply = pptp_control_packet(4, 42, Ingress);
    let coalesced = edit(req.clone(), |p| {
        let second = p.payload_bytes.clone();
        p.payload_bytes
            .extend(second.into_iter().map(|(i, b)| (16 + i, b)));
        p.tot_len += 16;
        std::mem::swap(&mut p.local_port, &mut p.remote_port);
    });
    check(
        &entry,
        &[coalesced],
        &["send_control_message"],
        Some("pptp_control"),
    );
    check(
        &entry,
        &[reply],
        &["receive_control_message"],
        Some("pptp_control"),
    );
    for bad in [
        byte(&req, 1, 15),
        byte(&req, 3, 2),
        byte(&req, 4, 0),
        byte(&req, 9, 6),
        byte(&req, 9, 16),
        byte(&req, 11, 1),
        edit(req.clone(), |p| {
            p.payload_bytes.remove(&10);
        }),
        edit(req.clone(), |p| p.remote_port = Some(1724)),
        edit(req, |p| {
            p.tot_len -= 1;
            p.payload_bytes.remove(&15);
        }),
    ] {
        check(&entry, &[bad], &[], None);
    }
}

#[test]
fn pptp_data_is_not_plain_gre_or_an_ack_only_frame() {
    let data = Entry::new("pptp", "data", 0);
    let gre = Entry::new("gre", "encap", 0);
    let packet = |bytes: &[u8]| gre_packet_fact(3, Egress, bytes);
    let mut msg = vec![0x30, 1, 0x88, 0x0b, 0, 3, 0, 1, 0, 0, 0, 1, 0, 0x21, 0x45];
    check(
        &data,
        &[packet(&msg)],
        &["send_gre_data"],
        Some("pptp_data"),
    );
    check(&gre, &[packet(&msg)], &[], None);
    for (i, b) in [
        (0, 0x20),
        (1, 0),
        (2, 8),
        (3, 0),
        (5, 2),
        (7, 0),
        (13, 0x20),
    ] {
        let mut bad = msg.clone();
        bad[i] = b;
        check(&data, &[packet(&bad)], &[], None);
    }
    msg[1] = 0x81;
    msg.splice(12..12, [0, 0, 0, 1]);
    check(
        &data,
        &[gre_packet_fact(3, Ingress, &msg)],
        &["receive_gre_data"],
        Some("pptp_data"),
    );
    check(
        &data,
        &[packet(&[0x20, 0x81, 0x88, 0x0b, 0, 0, 0, 1, 0, 0, 0, 1])],
        &[],
        None,
    );
}
