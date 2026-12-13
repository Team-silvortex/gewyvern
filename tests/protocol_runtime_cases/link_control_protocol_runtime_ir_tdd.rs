//! Prepared PacketMeta observations. These are not live Ethernet captures.
use crate::control_fixture::{byte, check, edit};
use crate::package_fixture::Entry;
use crate::support::control::{
    arp_packet_fact, icmp_packet_fact, icmpv6_packet_fact, ndp_packet_fact,
};
use gewyvern::export::ExportBundle;
use gewyvern::ledger::PacketDir::{Egress, Ingress};
use std::time::{Duration, SystemTime};

#[test]
fn link_control_requires_complete_consistent_headers_not_selection_or_route() {
    for (family, name, fact, phase, last) in [
        (
            "arp",
            "request",
            arp_packet_fact(3, Egress, 1),
            "send_who_has",
            27,
        ),
        (
            "arp",
            "reply",
            arp_packet_fact(3, Ingress, 2),
            "receive_is_at",
            27,
        ),
        (
            "ndp",
            "solicit",
            ndp_packet_fact(3, Egress, 135),
            "send_neighbor_solicitation",
            23,
        ),
        (
            "ndp",
            "advertise",
            ndp_packet_fact(3, Ingress, 136),
            "receive_neighbor_advertisement",
            23,
        ),
        (
            "icmp",
            "unreachable",
            icmp_packet_fact(3, 42, Ingress, 3),
            "receive_unreachable",
            35,
        ),
        (
            "icmpv6",
            "unreachable",
            icmpv6_packet_fact(3, 42, Ingress, 1),
            "receive_unreachable",
            47,
        ),
    ] {
        let entry = Entry::new(family, name, 0);
        let op = format!("{family}_{name}");
        check(&entry, &[], &[], None);
        check(&entry, std::slice::from_ref(&fact), &[phase], Some(&op));
        let split = edit(fact.clone(), |p| {
            let first = std::array::from_fn(|i| p.payload_bytes.remove(&(i as u16)).unwrap());
            p.payload_prefix4 = Some(u32::from_be_bytes(first));
            p.payload_prefix2 = Some(u16::from_be_bytes([first[0], first[1]]));
        });
        check(&entry, &[split], &[phase], Some(&op));
        for bad in [
            edit(fact.clone(), |p| {
                p.dir = if p.dir == Egress { Ingress } else { Egress }
            }),
            edit(fact.clone(), |p| p.l3_proto ^= 1),
            edit(fact.clone(), |p| p.l4_proto = 17),
            edit(fact.clone(), |p| p.remote_port = Some(53)),
            edit(fact.clone(), |p| p.tot_len -= 1),
            edit(fact.clone(), |p| p.payload_byte1 = Some(255)),
            edit(fact.clone(), |p| {
                p.payload_bytes.remove(&last);
            }),
            edit(fact.clone(), |p| {
                p.payload_bytes.remove(&6);
            }),
            edit(fact.clone(), |p| p.payload_bytes.retain(|&i, _| i < 8)),
        ] {
            check(&entry, &[bad], &[], None);
        }
    }
}

#[test]
fn arp_checks_address_widths_and_opcode_and_ndp_checks_target_and_code() {
    for (name, dir, op) in [("request", Egress, 1), ("reply", Ingress, 2)] {
        let entry = Entry::new("arp", name, 0);
        let arp = arp_packet_fact(3, dir, op);
        for (offset, wrong) in [(1, 2), (2, 0x86), (4, 8), (5, 16), (6, 1), (7, 3 - op)] {
            check(&entry, &[byte(&arp, offset, wrong)], &[], None);
        }
    }
    for (name, dir, ty) in [("solicit", Egress, 135), ("advertise", Ingress, 136)] {
        let entry = Entry::new("ndp", name, 0);
        let ndp = ndp_packet_fact(3, dir, ty);
        for bad in [
            byte(&ndp, 0, 134),
            byte(&ndp, 1, 1),
            byte(&ndp, 8, 0xff),
            edit(ndp, |p| p.payload_bytes.extend((8..24).map(|i| (i, 0)))),
        ] {
            check(&entry, &[bad], &[], None);
        }
    }
}

#[test]
fn unreachable_checks_code_and_quoted_ip_family_and_accounts_for_ipv4_options() {
    for (family, fact, max_code, wrong_version) in [
        ("icmp", icmp_packet_fact(3, 42, Ingress, 3), 15, 0x60),
        ("icmpv6", icmpv6_packet_fact(3, 42, Ingress, 1), 9, 0x45),
    ] {
        let entry = Entry::new(family, "unreachable", 0);
        check(
            &entry,
            &[byte(&fact, 1, max_code)],
            &["receive_unreachable"],
            Some(&format!("{family}_unreachable")),
        );
        check(&entry, &[byte(&fact, 1, max_code + 1)], &[], None);
        check(&entry, &[byte(&fact, 8, wrong_version)], &[], None);
    }
    let entry = Entry::new("icmp", "unreachable", 0);
    let fact = icmp_packet_fact(3, 42, Ingress, 3);
    for bad in [
        byte(&fact, 8, 0x44),
        byte(&fact, 8, 0x46),
        byte(&fact, 11, 27),
    ] {
        check(&entry, &[bad], &[], None);
    }
    let options = edit(byte(&fact, 8, 0x4f), |p| {
        p.tot_len += 40;
        p.payload_bytes.insert(11, 100);
        p.payload_bytes.extend((36..76).map(|i| (i, 0)));
    });
    check(
        &entry,
        &[options],
        &["receive_unreachable"],
        Some("icmp_unreachable"),
    );
}

#[test]
fn echo_requires_ordered_same_socket_id_and_sequence_but_keeps_single_stages() {
    let tx = "send_echo_request";
    let rx = "receive_echo_reply";
    for (family, req, rep) in [
        (
            "icmp",
            icmp_packet_fact(3, 42, Egress, 8),
            icmp_packet_fact(4, 42, Ingress, 0),
        ),
        (
            "icmpv6",
            icmpv6_packet_fact(3, 42, Egress, 128),
            icmpv6_packet_fact(4, 42, Ingress, 129),
        ),
    ] {
        let entry = Entry::new(family, "echo", 0);
        let op = format!("{family}_echo");
        check(&entry, &[], &[], None);
        check(&entry, std::slice::from_ref(&req), &[tx], None);
        check(&entry, std::slice::from_ref(&rep), &[rx], None);
        for bad in [
            byte(&req, 1, 1),
            edit(req.clone(), |p| p.tot_len -= 1),
            edit(req.clone(), |p| {
                p.payload_bytes.remove(&7);
            }),
            edit(req.clone(), |p| p.payload_byte5 = Some(0)),
        ] {
            check(&entry, &[bad, rep.clone()], &[rx], None);
        }
        for offset in 4..8 {
            check(
                &entry,
                &[req.clone(), byte(&rep, offset, 77)],
                &[tx, rx],
                None,
            );
        }
        check(
            &entry,
            &[req.clone(), edit(rep.clone(), |p| p.sk_cookie = Some(43))],
            &[tx, rx],
            None,
        );
        let mut early = rep.clone();
        early.ts = SystemTime::UNIX_EPOCH;
        check(&entry, &[req.clone(), early], &[tx, rx], None);
        let (mut first, mut last) = (rep.clone(), req.clone());
        std::mem::swap(&mut first.id, &mut last.id);
        std::mem::swap(&mut first.ts, &mut last.ts);
        check(&entry, &[first, last], &[rx, tx], None);
        for cookie in [None, Some(0)] {
            let without_cookie = |f| edit(f, |p| p.sk_cookie = cookie);
            check(
                &entry,
                &[without_cookie(req.clone()), without_cookie(rep.clone())],
                &[tx, rx],
                None,
            );
        }
        let zero = |f| edit(f, |p| p.payload_bytes.extend((4..8).map(|i| (i, 0))));
        let export = check(
            &entry,
            &[zero(req.clone()), zero(rep.clone())],
            &[tx, rx],
            Some(&op),
        );
        let json = export.to_json();
        let invalid = json.replace(&format!("{family}_echo_request"), "unknown_control");
        assert_ne!(invalid, json);
        assert!(ExportBundle::from_json(&invalid).is_err());

        let mut later = rep.clone();
        later.id.0 = 5;
        later.ts += Duration::from_millis(10);
        check(
            &entry,
            &[req.clone(), byte(&rep, 7, 99), later.clone()],
            &[tx, rx, rx],
            Some(&op),
        );
        let mut second = req.clone();
        second.id.0 = 4;
        second.ts += Duration::from_millis(10);
        check(
            &entry,
            &[req.clone(), second.clone(), later.clone()],
            &[tx, tx, rx],
            None,
        );
        check(
            &entry,
            &[req, byte(&second, 7, 2), later],
            &[tx, tx, rx],
            Some(&op),
        );
    }
}

#[test]
fn echo_pending_keys_are_bounded_without_evicting_an_ambiguous_request() {
    let entry = Entry::new("icmp", "echo", 0);
    for count in [64, 65] {
        let mut facts: Vec<_> = (0..count)
            .map(|i| byte(&icmp_packet_fact(3 + i, 42, Egress, 8), 7, i as u8))
            .collect();
        facts.push(icmp_packet_fact(3 + count, 42, Ingress, 0));
        let mut phases = vec!["send_echo_request"; count as usize];
        phases.push("receive_echo_reply");
        check(
            &entry,
            &facts,
            &phases,
            (count == 64).then_some("icmp_echo"),
        );
    }
}
