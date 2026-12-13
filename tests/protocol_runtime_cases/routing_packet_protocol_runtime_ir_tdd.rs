//! Offline calibrated messages, not a routing daemon or a live capture.
use crate::control_fixture::{byte, check, edit};
use crate::package_fixture::Entry;
use crate::support::control::{bgp_packet_fact, ospf_packet_fact, rip_message, rip_packet_fact};
use gewyvern::export::ExportBundle;
use gewyvern::ledger::{
    FactEnvelope,
    PacketDir::{Egress, Ingress},
};

fn append(fact: &FactEnvelope, tail: &[u8]) -> FactEnvelope {
    edit(fact.clone(), |p| {
        let offset = p.payload_bytes.len() as u16;
        p.payload_bytes.extend((offset..).zip(tail.iter().copied()));
        p.tot_len += tail.len() as u32;
    })
}

#[test]
fn routing_packet_requires_a_complete_observation_even_without_the_reverse_direction() {
    for (family, name, fact, gap) in [
        ("bgp", "open", bgp_packet_fact(3, 42, Egress, 1), 28),
        ("bgp", "keepalive", bgp_packet_fact(3, 42, Egress, 4), 12),
        ("ospf", "hello", ospf_packet_fact(3, Egress, 1), 43),
        ("ospf", "dbdesc", ospf_packet_fact(3, Egress, 2), 31),
    ] {
        let entry = Entry::new(family, name, if family == "bgp" { 179 } else { 0 });
        let op = format!("{family}_{name}");
        let tx = format!("send_{name}");
        let rx = format!("receive_{name}");
        check(&entry, &[], &[], None);
        let export = check(&entry, std::slice::from_ref(&fact), &[&tx], Some(&op));
        let json = export.to_json();
        let invalid = json.replace(&format!("{family}_{tx}"), "unknown_routing_kind");
        assert_ne!(invalid, json);
        assert!(ExportBundle::from_json(&invalid).is_err());
        check(
            &entry,
            &[edit(fact.clone(), |p| p.dir = Ingress)],
            &[&rx],
            Some(&op),
        );
        for bad in [
            edit(fact.clone(), |p| p.tot_len -= 1),
            edit(fact.clone(), |p| p.remote_port = Some(1234)),
            edit(fact.clone(), |p| p.l3_proto = 0x0806),
            edit(fact.clone(), |p| p.l4_proto = 17),
            edit(fact.clone(), |p| p.payload_byte0 = Some(0)),
            edit(fact.clone(), |p| {
                p.payload_bytes.remove(&gap);
            }),
            edit(fact.clone(), |p| {
                p.payload_bytes.retain(|&i, _| matches!(i, 0 | 1 | 18))
            }),
        ] {
            check(&entry, &[bad], &[], None);
        }
    }
}

#[test]
fn tcp_state_on_port_179_is_not_a_bgp_message() {
    for name in ["open", "keepalive"] {
        let entry = Entry::new("bgp", name, 179);
        let tcp = crate::support::tcp_state_fact_with_ports(3, 42, 2, 3, 50179, 179);
        let export = check(&entry, &[tcp], &[], None);
        assert!(
            export
                .program_flows
                .iter()
                .flat_map(|f| &f.stages)
                .any(|s| s.phase.as_deref() == Some("establish"))
        );
    }
}

#[test]
fn bgp_open_walks_classic_parameters_and_keepalive_stops_at_its_own_length() {
    let open = Entry::new("bgp", "open", 179);
    let keep = Entry::new("bgp", "keepalive", 179);
    let msg = bgp_packet_fact(3, 42, Egress, 1);
    for (offset, value) in [
        (9, 0),
        (17, 19),
        (18, 4),
        (19, 3),
        (23, 1),
        (23, 2),
        (28, 1),
    ] {
        check(&open, &[byte(&msg, offset, value)], &[], None);
    }
    let params = append(&byte(&byte(&msg, 17, 33), 28, 4), &[2, 2, 2, 0]);
    check(
        &open,
        std::slice::from_ref(&params),
        &["send_open"],
        Some("bgp_open"),
    );
    check(&open, &[byte(&params, 30, 3)], &[], None);
    check(&open, &[byte(&params, 29, 255)], &[], None);
    let ipv6 = edit(byte(&msg, 23, 0), |p| {
        p.l3_proto = 0x86dd;
        p.tot_len += 20;
    });
    check(&open, &[ipv6], &["send_open"], Some("bgp_open"));

    let alive = bgp_packet_fact(3, 42, Ingress, 4);
    let next = append(&alive, &[0xff; 16]);
    check(
        &keep,
        std::slice::from_ref(&next),
        &["receive_keepalive"],
        Some("bgp_keepalive"),
    );
    check(&keep, &[byte(&next, 17, 20)], &[], None);
    check(&keep, &[byte(&alive, 18, 1)], &[], None);
    check(&keep, &[msg], &[], None);
    check(&open, &[alive], &[], None);
}

#[test]
fn ospf_hello_neighbors_and_dd_summaries_use_different_record_widths() {
    let hello = Entry::new("ospf", "hello", 0);
    let dd = Entry::new("ospf", "dbdesc", 0);
    let h = ospf_packet_fact(3, Ingress, 1);
    let d = ospf_packet_fact(3, Ingress, 2);
    for bad in [
        byte(&h, 0, 3),
        byte(&h, 1, 2),
        byte(&h, 3, 48),
        byte(&h, 15, 1),
        byte(&h, 29, 0),
        byte(&h, 35, 0),
        byte(&append(&h, &[1, 2]), 3, 46),
        edit(h.clone(), |p| p.local_port = Some(89)),
        d.clone(),
    ] {
        check(&hello, &[bad], &[], None);
    }
    let neighbor = byte(&append(&h, &[192, 0, 2, 2]), 3, 48);
    check(&hello, &[neighbor], &["receive_hello"], Some("ospf_hello"));

    let mut lsa = [0; 20];
    lsa[3] = 1;
    lsa[19] = 48;
    let summary = byte(&byte(&append(&d, &lsa), 3, 52), 27, 1);
    check(
        &dd,
        std::slice::from_ref(&summary),
        &["receive_dbdesc"],
        Some("ospf_dbdesc"),
    );
    for bad in [
        h,
        byte(&d, 27, 4),
        byte(&d, 27, 8),
        byte(&append(&byte(&d, 27, 1), &lsa[..19]), 3, 51),
        byte(&summary, 27, 7),
        byte(&summary, 51, 19),
    ] {
        check(&dd, &[bad], &[], None);
    }
}

#[test]
fn rip_table_query_is_not_an_unreachable_response() {
    let request = Entry::new("rip", "request", 520);
    let response = Entry::new("rip", "response", 520);
    let failure = Entry::new("rip", "unreachable", 520);
    let mut table = vec![0; 24];
    table[0] = 1;
    table[1] = 2;
    table[23] = 16;
    request.check_udp(Egress, &table, Some("send_request"));
    request.check_udp(Ingress, &table, None);
    request.check_udp(Egress, &rip_message(1, &[1, 1]), Some("send_request"));
    failure.check_udp(Ingress, &table, None);
    table[0] = 2;
    response.check_udp(Ingress, &table, None);
    failure.check_udp(Ingress, &table, None);
    table[0] = 1;
    table[23] = 15;
    request.check_udp(Egress, &table, None);
}

#[test]
fn rip_unreachable_checks_every_full_width_metric_and_rejects_incomplete_updates() {
    let response = Entry::new("rip", "response", 520);
    let failure = Entry::new("rip", "unreachable", 520);
    for metrics in [&[1, 16][..], &[16, 1], &[1, 2, 16, 3]] {
        let msg = rip_message(2, metrics);
        response.check_udp(Ingress, &msg, Some("receive_response"));
        failure.check_udp(Ingress, &msg, Some("receive_metric16"));
        failure.check_udp(Egress, &msg, None);
    }
    let normal = rip_message(2, &[1, 15]);
    response.check_udp(Ingress, &normal, Some("receive_response"));
    failure.check_udp(Ingress, &normal, None);
    let msg = rip_message(2, &[16, 1]);
    let mut auth = msg.clone();
    auth[4..6].fill(0xff);
    let mut reserved = msg.clone();
    reserved[3] = 1;
    let mut version = msg.clone();
    version[1] = 1;
    for bad in [
        auth,
        reserved,
        version,
        msg[..43].to_vec(),
        rip_message(2, &[]),
        rip_message(2, &[0x110]),
        rip_message(2, &[0]),
        rip_message(2, &[16, 17]),
    ] {
        response.check_udp(Ingress, &bad, None);
        failure.check_udp(Ingress, &bad, None);
    }

    let mut metrics = [1; 25];
    metrics[24] = 16;
    let full = rip_packet_fact(3, 42, Ingress, &rip_message(2, &metrics));
    check(
        &failure,
        std::slice::from_ref(&full),
        &["receive_metric16"],
        Some("rip_unreachable"),
    );
    for bad in [
        edit(full.clone(), |p| p.payload_bytes.retain(|&i, _| i < 128)),
        edit(full.clone(), |p| p.remote_port = Some(521)),
        edit(full.clone(), |p| p.l3_proto = 0x86dd),
        edit(full.clone(), |p| p.tot_len -= 20),
        edit(full.clone(), |p| p.payload_byte0 = Some(1)),
        append(&full, &[0; 20]),
    ] {
        check(&failure, &[bad], &[], None);
    }
}
