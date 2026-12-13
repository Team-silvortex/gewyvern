//! Packet facts only: no host routes, real peer or tunnel device required.
use crate::control_fixture::{byte, check, edit};
use crate::package_fixture::Entry;
use crate::support::tunnel::{ETHERNET, geneve, gre_packet_fact, ipv4, keyed_gre, udp, vxlan};
use gewyvern::export::ExportBundle;
use gewyvern::ir::{FlowPredicate, TunnelPacketKind};
use gewyvern::ledger::{
    FactEnvelope,
    PacketDir::{Egress, Ingress},
};

fn gre(bytes: &[u8]) -> FactEnvelope {
    gre_packet_fact(3, Egress, bytes)
}

#[test]
fn tunnel_packet_selection_or_route_never_qualifies_alone() {
    for (family, name, port) in [
        ("gre", "encap", 0),
        ("gre", "keepalive", 0),
        ("vxlan", "encap", 4789),
        ("vxlan", "vni", 4789),
        ("geneve", "encap", 6081),
        ("geneve", "options", 6081),
    ] {
        let entry = Entry::new(family, name, port);
        check(&entry, &[], &[], None);
        let legacy = match port {
            0 => gre(&[0, 0]),
            4789 => udp(3, Egress, port, &[8]),
            _ => udp(3, Egress, port, &[4]),
        };
        check(&entry, &[legacy], &[], None);
    }
}

#[test]
fn gre_optional_words_change_the_inner_offset_and_version_one_is_not_grev0() {
    let encap = Entry::new("gre", "encap", 0);
    let keep = Entry::new("gre", "keepalive", 0);
    for flags in [0u8, 0x10, 0x20, 0x80, 0xb0] {
        let mut bytes = vec![flags, 0, 8, 0];
        bytes.resize(4 + 4 * flags.count_ones() as usize, 0);
        bytes.extend(ipv4());
        check(
            &encap,
            &[gre(&bytes)],
            &["send_encapsulated_packet"],
            Some("gre_encap"),
        );
        check(&keep, &[gre(&bytes)], &[], None);
        bytes.pop();
        check(&encap, &[gre(&bytes)], &[], None);
    }
    let keyed = gre(&keyed_gre());
    for bad in [
        byte(&keyed, 0, 0x40),
        byte(&keyed, 1, 1),
        byte(&keyed, 2, 0x86),
        byte(&keyed, 8, 0x65),
        byte(&keyed, 11, 21),
        edit(keyed.clone(), |p| {
            p.payload_bytes.remove(&5);
        }),
        edit(keyed.clone(), |p| p.local_port = Some(47)),
        edit(keyed.clone(), |p| p.l4_proto = 17),
        edit(keyed.clone(), |p| p.payload_prefix4 = Some(0)),
        gre(&[0; 4]),
        gre(&[0x80, 0, 8, 0, 0, 0, 1, 0]),
    ] {
        check(&encap, &[bad], &[], None);
    }
    let mut ethernet = vec![0, 0, 0x65, 0x58];
    ethernet.extend(ETHERNET);
    check(
        &encap,
        &[gre(&ethernet)],
        &["send_encapsulated_packet"],
        Some("gre_encap"),
    );
    let mut v6 = vec![0, 0, 0x86, 0xdd, 0x60];
    v6.resize(44, 0);
    let outer_v6 = edit(gre_packet_fact(3, Ingress, &v6), |p| {
        p.l3_proto = 0x86dd;
        p.tot_len += 20;
    });
    check(
        &encap,
        &[outer_v6],
        &["receive_encapsulated_packet"],
        Some("gre_encap"),
    );
}

#[test]
fn gre_keepalive_requires_an_empty_pt_zero_header_or_its_ipv4_wrapper() {
    let entry = Entry::new("gre", "keepalive", 0);
    let mut bytes = vec![0, 0, 8, 0];
    bytes.extend(ipv4());
    bytes[7] = 24;
    bytes[13] = 47;
    bytes.extend([0; 4]);
    let probe = gre(&bytes);
    check(
        &entry,
        std::slice::from_ref(&probe),
        &["send_keepalive"],
        Some("gre_keepalive"),
    );
    check(
        &entry,
        &[gre_packet_fact(3, Ingress, &[0; 4])],
        &["receive_keepalive"],
        Some("gre_keepalive"),
    );
    for bad in [
        gre(&[0; 5]),
        gre(&[0, 0, 8, 0]),
        edit(gre(&[0; 4]), |p| p.payload_byte4 = Some(0)),
        byte(&probe, 7, 20),
        byte(&probe, 10, 0x20),
        byte(&probe, 13, 17),
        byte(&probe, 27, 1),
        edit(probe.clone(), |p| p.tot_len += 1),
        edit(probe, |p| {
            p.payload_bytes.remove(&26);
        }),
    ] {
        check(&entry, &[bad], &[], None);
    }
}

#[test]
fn overlay_destination_scope_is_reversed_for_inbound_facts_not_source_port_matches() {
    for (family, name, port, kind, bytes, suffix) in [
        (
            "vxlan",
            "encap",
            4789,
            TunnelPacketKind::Vxlan,
            vxlan(),
            "overlay_packet",
        ),
        (
            "vxlan",
            "vni",
            4789,
            TunnelPacketKind::Vxlan,
            vxlan(),
            "vni_marked_packet",
        ),
        (
            "geneve",
            "encap",
            6081,
            TunnelPacketKind::GeneveEncap,
            geneve(&[]),
            "overlay_packet",
        ),
        (
            "geneve",
            "options",
            6081,
            TunnelPacketKind::GeneveOptions,
            geneve(&[1, 2, 3, 0]),
            "optioned_packet",
        ),
    ] {
        let entry = Entry::new(family, name, port);
        for (dir, action) in [(Egress, "send"), (Ingress, "receive")] {
            let predicate = FlowPredicate::TunnelPacketObserved { dir, kind };
            let scope = predicate.observation_scope().unwrap();
            assert_eq!(scope.local_port, (dir == Ingress).then_some(port));
            assert_eq!(scope.remote_port, (dir == Egress).then_some(port));
            let packet = udp(3, dir, port, &bytes);
            let phase = format!("{action}_{suffix}");
            let op = format!("{family}_{name}");
            let export = check(&entry, std::slice::from_ref(&packet), &[&phase], Some(&op));
            let json = export.to_json();
            let invalid = json.replace("tunnel_packet_observed", "unknown_tunnel");
            assert_ne!(json, invalid);
            assert!(ExportBundle::from_json(&invalid).is_err());
            let v6 = edit(packet.clone(), |p| {
                p.l3_proto = 0x86dd;
                p.tot_len += 20;
            });
            check(&entry, &[v6], &[&phase], Some(&op));
            for bad in [
                edit(packet.clone(), |p| {
                    std::mem::swap(&mut p.local_port, &mut p.remote_port)
                }),
                edit(packet.clone(), |p| p.l4_proto = 6),
                edit(packet.clone(), |p| p.tot_len = u32::MAX),
                edit(packet.clone(), |p| p.payload_byte0 = Some(0xff)),
                edit(packet.clone(), |p| {
                    p.payload_bytes.remove(&6);
                }),
                edit(packet.clone(), |p| p.tot_len = 28 + 8),
            ] {
                check(&entry, &[bad], &[], None);
            }
        }
    }
}

#[test]
fn vxlan_needs_the_classic_header_and_inner_ethernet_not_just_the_i_bit() {
    let entry = Entry::new("vxlan", "vni", 4789);
    let bytes = vxlan();
    for (i, value) in [(0, 0), (0, 0x0c), (2, 1), (7, 1), (20, 0)] {
        let mut bad = bytes.clone();
        bad[i] = value;
        check(&entry, &[udp(3, Ingress, 4789, &bad)], &[], None);
    }
    check(&entry, &[udp(3, Ingress, 4789, &bytes[..21])], &[], None);
    let prefix = edit(udp(3, Ingress, 4789, &bytes), |p| {
        p.payload_bytes.retain(|&i, _| i < 22);
    });
    check(
        &entry,
        &[prefix],
        &["receive_vni_marked_packet"],
        Some("vxlan_vni"),
    );
}

#[test]
fn geneve_checks_each_option_boundary_and_the_critical_bit_across_the_whole_list() {
    let encap = Entry::new("geneve", "encap", 6081);
    let options = Entry::new("geneve", "options", 6081);
    let packet = |bytes: &[u8]| udp(3, Ingress, 6081, bytes);
    check(&options, &[packet(&geneve(&[]))], &[], None);
    let short = geneve(&[1, 2, 3, 0]);
    let mut mixed = geneve(&[1, 2, 3, 0, 1, 2, 0x81, 1, 1, 2, 3, 4]);
    mixed[1] = 0x40;
    let long = geneve(&[1, 2, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    for msg in [&short, &mixed, &long] {
        check(
            &options,
            &[packet(msg)],
            &["receive_optioned_packet"],
            Some("geneve_options"),
        );
        check(
            &encap,
            &[packet(msg)],
            &["receive_overlay_packet"],
            Some("geneve_encap"),
        );
    }
    for (i, value) in [
        (0, 0x43),
        (0, 63),
        (1, 0),
        (1, 0xc0),
        (2, 0),
        (7, 1),
        (14, 1),
        (15, 2),
        (15, 0x21),
    ] {
        let mut bad = mixed.clone();
        bad[i] = value;
        check(&options, &[packet(&bad)], &[], None);
        check(&encap, &[packet(&bad)], &[], None);
    }
    let mut direct = vec![0, 0, 8, 0, 0, 0, 0, 0];
    direct.extend(ipv4());
    check(
        &encap,
        &[packet(&direct)],
        &["receive_overlay_packet"],
        Some("geneve_encap"),
    );
    let max = geneve(&[1, 2, 3, 0].repeat(63));
    let truncated = packet(&max);
    check(&options, std::slice::from_ref(&truncated), &[], None);
    check(&encap, std::slice::from_ref(&truncated), &[], None);
    let complete = edit(truncated, |p| p.payload_bytes = (0..).zip(max).collect());
    check(
        &options,
        &[complete],
        &["receive_optioned_packet"],
        Some("geneve_options"),
    );
}
