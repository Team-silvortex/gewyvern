//! Offline client-side envelopes only. Verify both packages, stages, operation
//! qualification and reason/IR replay through the common fixture checker.
use crate::control_fixture::{check, edit};
use crate::package_fixture::Entry;
use crate::support::{
    identity::{der, envelope, kerberos, radius},
    udp_message::datagram,
};
use gewyvern::ledger::{
    FactEnvelope,
    PacketDir::{self, Egress, Ingress},
};

fn k(id: u64, dir: PacketDir, tag: u8) -> FactEnvelope {
    datagram(id, 42, dir, (53000, 88), &kerberos(tag))
}

fn r(id: u64, dir: PacketDir, code: u8, identifier: u8) -> FactEnvelope {
    datagram(id, 42, dir, (53000, 1812), &radius(code, identifier))
}

#[test]
fn kerberos_ordered_envelopes_are_not_port_or_first_octet_matches() {
    for (name, tag, result, sent, received, op) in [
        (
            "as",
            0x6a,
            0x6b,
            "send_as_request",
            "receive_as_reply",
            "kerberos_as",
        ),
        (
            "tgs",
            0x6c,
            0x6d,
            "send_tgs_request",
            "receive_tgs_reply",
            "kerberos_tgs",
        ),
        (
            "as-error",
            0x6a,
            0x7e,
            "send_as_request",
            "receive_error",
            "kerberos_as_error",
        ),
    ] {
        let entry = Entry::new("kerberos", name, 88);
        check(&entry, &[], &[], None);
        check(
            &entry,
            &[
                datagram(3, 42, Egress, (53000, 88), &[tag]),
                datagram(4, 42, Ingress, (53000, 88), &[result]),
            ],
            &[],
            None,
        );
        check(&entry, &[k(3, Ingress, result)], &[received], None);
        check(
            &entry,
            &[k(3, Ingress, result), k(4, Egress, tag)],
            &[received, sent],
            None,
        );
        let pair = [k(3, Egress, tag), k(4, Ingress, result)];
        check(&entry, &pair, &[sent, received], Some(op));
        for other in [
            edit(pair[1].clone(), |p| p.local_port = Some(53001)),
            edit(pair[1].clone(), |p| p.sk_cookie = Some(43)),
            edit(pair[1].clone(), |p| p.netns = 3),
        ] {
            check(&entry, &[pair[0].clone(), other], &[sent, received], None);
        }
        for i in [1, 2, 3, 4, 8, 13, 14, 15] {
            let mut malformed = kerberos(result);
            malformed[i] ^= 1;
            check(
                &entry,
                &[
                    pair[0].clone(),
                    datagram(4, 42, Ingress, (53000, 88), &malformed),
                ],
                &[sent],
                None,
            );
        }
    }
}

#[test]
fn kerberos_der_bounds_accept_canonical_long_lengths_but_not_partial_fields() {
    let entry = Entry::new("kerberos", "as", 88);
    let send = |bytes: &[u8]| datagram(3, 42, Egress, (53000, 88), bytes);
    let request = kerberos(0x6a);
    let mut nonminimal = vec![0x6a, 0x81];
    nonminimal.extend(&request[1..]);
    let mut trailing = request.clone();
    trailing.push(0);
    for bad in [
        nonminimal.as_slice(),
        &trailing,
        &request[..14],
        &[0x6a, 0x80, 0, 0],
        &[0x6a, 0x82, 0xff, 0xff],
    ] {
        check(&entry, &[send(bad)], &[], None);
    }
    for n in [110, 128, 260, 500] {
        let mut fields = request[4..14].to_vec();
        fields.extend(der(0xa3, &der(0x30, &vec![0; n])));
        fields.extend(&request[14..]);
        let large = envelope(0x6a, &fields);
        if large.len() <= 512 {
            check(
                &entry,
                &[send(&large), k(4, Ingress, 0x6b)],
                &["send_as_request", "receive_as_reply"],
                Some("kerberos_as"),
            );
        } else {
            check(&entry, &[send(&large)], &[], None);
        }
    }
}

#[test]
fn kerberos_error_does_not_guess_between_outstanding_as_and_tgs() {
    let entry = Entry::new("kerberos", "as-error", 88);
    let phases = ["send_as_request", "receive_error"];
    check(
        &entry,
        &[k(3, Egress, 0x6c), k(4, Ingress, 0x7e)],
        &phases[1..],
        None,
    );
    for facts in [
        [k(3, Egress, 0x6a), k(4, Egress, 0x6c), k(5, Ingress, 0x7e)],
        [k(3, Egress, 0x6c), k(4, Egress, 0x6a), k(5, Ingress, 0x7e)],
        [k(3, Egress, 0x6a), k(4, Ingress, 0x6b), k(5, Ingress, 0x7e)],
    ] {
        check(&entry, &facts, &phases, None);
    }
    check(
        &entry,
        &[k(3, Egress, 0x6a), k(4, Egress, 0x6a), k(5, Ingress, 0x7e)],
        &["send_as_request", "send_as_request", "receive_error"],
        None,
    );
    // A stray TGS-REP cannot retire a pending AS request.
    check(
        &entry,
        &[k(3, Egress, 0x6a), k(4, Ingress, 0x6d), k(5, Ingress, 0x7e)],
        &phases,
        Some("kerberos_as_error"),
    );
    check(
        &entry,
        &[
            k(3, Egress, 0x6c),
            k(4, Ingress, 0x6d),
            k(5, Egress, 0x6a),
            k(6, Ingress, 0x7e),
        ],
        &phases,
        Some("kerberos_as_error"),
    );
}

#[test]
fn radius_outcomes_need_an_unambiguous_identifier_on_one_socket() {
    for (name, code, phase, op) in [
        ("access", 2, "receive_access_accept", "radius_access"),
        ("denied", 3, "receive_access_reject", "radius_denied"),
        (
            "challenge",
            11,
            "receive_access_challenge",
            "radius_challenge",
        ),
    ] {
        let entry = Entry::new("radius", name, 1812);
        let phases = ["send_access_request", phase];
        check(&entry, &[], &[], None);
        check(&entry, &[r(3, Ingress, code, 255)], &phases[1..], None);
        check(
            &entry,
            &[r(3, Ingress, code, 255), r(4, Egress, 1, 255)],
            &[phase, phases[0]],
            None,
        );
        check(
            &entry,
            &[r(3, Egress, 1, 255), r(4, Ingress, code, 255)],
            &phases,
            Some(op),
        );
        for other in [
            r(4, Ingress, code, 0),
            edit(r(4, Ingress, code, 255), |p| p.sk_cookie = Some(43)),
            edit(r(4, Ingress, code, 255), |p| p.local_port = Some(53002)),
            edit(r(4, Ingress, code, 255), |p| p.netns = 2),
        ] {
            check(&entry, &[r(3, Egress, 1, 255), other], &phases, None);
        }
        let anonymous = [r(3, Egress, 1, 255), r(4, Ingress, code, 255)]
            .map(|f| edit(f, |p| p.sk_cookie = None));
        check(&entry, &anonymous, &phases, None);
        let both = ["send_access_request", "send_access_request", phase];
        check(
            &entry,
            &[
                r(3, Egress, 1, 0),
                r(4, Egress, 1, 1),
                r(5, Ingress, code, 0),
            ],
            &both,
            Some(op),
        );
        check(
            &entry,
            &[
                r(3, Egress, 1, 0),
                r(4, Egress, 1, 0),
                r(5, Ingress, code, 0),
            ],
            &both,
            None,
        );
    }
}

#[test]
fn radius_can_drain_known_identifiers_without_reopening_or_unquarantining_them() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let default = include_str!("../../protocols/radius/access/main.gewy");
    let drain = default.replace(
        "transaction :ambiguous",
        "transaction :ambiguous, overflow: :drain_known",
    );
    let run = |source: &str, reply: u8| {
        let binding = compile_str(source).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        for id in 1..=65u8 {
            session.ingest(r(id.into(), Egress, 1, id));
        }
        // An unselected challenge retires 1. Identifier 2 becomes ambiguous.
        session.ingest(r(66, Ingress, 11, 1));
        session.ingest(r(67, Egress, 1, 2));
        session.ingest(r(68, Egress, 1, 65));
        session.ingest(r(69, Ingress, 2, reply));
        session.into_export_bundle()
    };
    let stopped = run(default, 3);
    let drained = run(&drain, 3);
    assert_eq!(stopped.program_flows, drained.program_flows);
    assert!(stopped.protocol_ir.is_empty());
    assert_eq!(drained.protocol_ir.len(), 1);
    for id in [1, 2, 65] {
        assert!(run(&drain, id).protocol_ir.is_empty(), "identifier {id}");
    }
}

#[test]
fn radius_challenge_retires_the_request_in_the_accept_view() {
    let access = Entry::new("radius", "access", 1812);
    let sent = "send_access_request";
    let received = "receive_access_accept";
    check(
        &access,
        &[
            r(3, Egress, 1, 7),
            r(4, Ingress, 11, 7),
            r(5, Ingress, 2, 7),
        ],
        &[sent, received],
        None,
    );
    check(
        &access,
        &[
            r(3, Egress, 1, 7),
            r(4, Ingress, 11, 8),
            r(5, Ingress, 2, 7),
        ],
        &[sent, received],
        Some("radius_access"),
    );
    check(
        &access,
        &[
            r(3, Egress, 1, 7),
            r(4, Ingress, 11, 7),
            r(5, Egress, 1, 8),
            r(6, Ingress, 2, 8),
        ],
        &[sent, sent, received],
        Some("radius_access"),
    );
}

#[test]
fn radius_declared_length_bounds_attributes_and_ignores_udp_padding() {
    let entry = Entry::new("radius", "access", 1812);
    let packet = |length: u16, tail: &[u8]| {
        let mut bytes = radius(2, 42);
        bytes[2..4].copy_from_slice(&length.to_be_bytes());
        bytes.extend(tail);
        datagram(4, 42, Ingress, (53000, 1812), &bytes)
    };
    let phases = ["send_access_request", "receive_access_accept"];
    for good in [
        packet(20, &[1, 0]),
        packet(23, &[18, 3, 0, 1, 0]),
        packet(26, &[18, 3, 0, 18, 3, 0]),
    ] {
        check(
            &entry,
            &[r(3, Egress, 1, 42), good],
            &phases,
            Some("radius_access"),
        );
    }
    for bad in [
        datagram(4, 42, Ingress, (53000, 1812), &[2]),
        packet(19, &[]),
        packet(21, &[]),
        packet(21, &[1]),
        packet(22, &[18, 0]),
        packet(23, &[18, 4, 0, 0]),
        packet(23, &[0, 3, 0]),
        packet(4097, &[]),
        edit(packet(23, &[18, 3, 0]), |p| {
            p.payload_bytes.remove(&21);
        }),
    ] {
        check(&entry, &[r(3, Egress, 1, 42), bad], &phases[..1], None);
    }
}
