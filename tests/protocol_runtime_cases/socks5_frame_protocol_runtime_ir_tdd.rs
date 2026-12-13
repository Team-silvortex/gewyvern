//! Aligned header samples only. No destination strings or credential values.
use crate::control_fixture::{check, edit};
use crate::package_fixture::Entry;
use crate::support::proxy::socks;
use gewyvern::ledger::{
    FactEnvelope,
    PacketDir::{self, Egress, Ingress},
};

const OFFER: &str = "send_method_greeting";
const SELECT: &str = "receive_method_selection";
const CONNECT: &str = "send_connect_request";
const SUCCESS: &str = "receive_connect_success";

fn frame(id: u64, dir: PacketDir, len: u32, bytes: &[u8]) -> FactEnvelope {
    socks(id, 42, 53000, dir, len, bytes)
}

#[test]
fn socks5_frame_does_not_count_connect_as_negotiation_or_infer_a_chain_from_a_reply() {
    for (name, len, header, phase) in [
        ("session", 10, &[5, 0, 0, 1][..], SUCCESS),
        ("auth", 22, &[5, 0, 0, 4], SUCCESS),
        ("denied", 10, &[5, 5, 0, 1], "receive_connect_denied"),
        ("auth-denied", 2, &[1, 0x81], "receive_auth_denied"),
        (
            "auth-connect-denied",
            10,
            &[5, 5, 0, 1],
            "receive_connect_denied",
        ),
    ] {
        let entry = Entry::new("socks5", name, 1080);
        check(&entry, &[], &[], None);
        check(&entry, &[frame(3, Ingress, len, header)], &[phase], None);
    }
    let entry = Entry::new("socks5", "session", 1080);
    check(
        &entry,
        &[
            frame(3, Egress, 10, &[5, 1, 0, 1]),
            frame(4, Ingress, 10, &[5, 0, 0, 1]),
        ],
        &[CONNECT, SUCCESS],
        None,
    );
}

#[test]
fn socks5_frame_pairs_offered_and_selected_method_and_checks_all_address_lengths() {
    let entry = Entry::new("socks5", "session", 1080);
    for (len, kind) in [(10, 1), (22, 4), (8, 3), (262, 3)] {
        let request = [5, 1, 0, kind, (len - 7) as u8];
        let reply = [5, 0, 0, kind, (len - 7) as u8];
        let facts = [
            frame(3, Egress, 4, &[5, 2, 2, 0]),
            frame(4, Ingress, 2, &[5, 0]),
            frame(5, Egress, len, &request),
            frame(6, Ingress, len, &reply),
        ];
        check(
            &entry,
            &facts,
            &[OFFER, SELECT, CONNECT, SUCCESS],
            Some("socks5_session"),
        );
        for malformed in [
            frame(3, Egress, len - 1, &request),
            frame(3, Ingress, len + 1, &reply),
        ] {
            check(&entry, &[malformed], &[], None);
        }
    }
    for bad in [
        frame(3, Egress, 3, &[5, 1, 2]),
        frame(3, Ingress, 2, &[5, 2]),
        frame(3, Egress, 4, &[5, 2, 0, 0]),
        frame(3, Egress, 4, &[5, 1, 0, 3]),
        frame(3, Egress, 10, &[5, 1, 0, 3]),
        frame(3, Egress, 7, &[5, 1, 0, 3, 0]),
        frame(3, Egress, 10, &[5, 1, 0, 2]),
        frame(3, Egress, 10, &[5, 2, 0, 1]),
        frame(3, Egress, 10, &[5, 1, 1, 1]),
        frame(3, Ingress, 10, &[5, 0, 1, 1]),
        frame(3, Ingress, 10, &[5, 5, 0, 1]),
        edit(frame(3, Egress, 3, &[5, 1, 0]), |p| {
            p.payload_prefix2 = Some(0x0502)
        }),
        edit(frame(3, Ingress, 2, &[5, 0]), |p| p.payload_byte4 = Some(0)),
        edit(frame(3, Ingress, 2, &[5, 0]), |p| p.l4_proto = 17),
        edit(frame(3, Ingress, 2, &[5, 0]), |p| p.remote_port = Some(443)),
    ] {
        check(&entry, &[bad], &[], None);
    }
}

#[test]
fn socks5_frame_requires_one_ordered_connection_not_just_a_list_of_phases() {
    let entry = Entry::new("socks5", "session", 1080);
    let offer = frame(3, Egress, 3, &[5, 1, 0]);
    let select = frame(4, Ingress, 2, &[5, 0]);
    let request = frame(5, Egress, 10, &[5, 1, 0, 1]);
    let reply = frame(6, Ingress, 10, &[5, 0, 0, 1]);
    for other in [
        edit(reply.clone(), |p| p.local_port = Some(53100)),
        edit(reply.clone(), |p| p.sk_cookie = Some(43)),
        edit(reply.clone(), |p| p.netns += 1),
    ] {
        check(
            &entry,
            &[offer.clone(), select.clone(), request.clone(), other],
            &[OFFER, SELECT, CONNECT, SUCCESS],
            None,
        );
    }
    check(
        &entry,
        &[
            frame(3, Ingress, 2, &[5, 0]),
            frame(4, Egress, 3, &[5, 1, 0]),
            request,
            reply,
        ],
        &[SELECT, OFFER, CONNECT, SUCCESS],
        None,
    );
}

#[test]
fn socks5_frame_auth_checks_envelope_only_and_separates_auth_from_connect_refusal() {
    let auth = Entry::new("socks5", "auth", 1080);
    let denied = Entry::new("socks5", "auth-denied", 1080);
    let mut facts = vec![
        frame(3, Egress, 4, &[5, 2, 0, 2]),
        frame(4, Ingress, 2, &[5, 2]),
        frame(5, Egress, 12, &[1, 5]),
        frame(6, Ingress, 2, &[1, 0x80]),
    ];
    check(
        &denied,
        &facts,
        &[OFFER, SELECT, "send_auth_request", "receive_auth_denied"],
        Some("socks5_auth_denied"),
    );
    check(&auth, &facts, &[OFFER, SELECT, "send_auth_request"], None);
    facts[3] = frame(6, Ingress, 2, &[1, 0]);
    facts.extend([
        frame(7, Egress, 22, &[5, 1, 0, 4]),
        frame(8, Ingress, 11, &[5, 0, 0, 3, 4]),
    ]);
    check(
        &auth,
        &facts,
        &[
            OFFER,
            SELECT,
            "send_auth_request",
            "receive_auth_ok",
            CONNECT,
            SUCCESS,
        ],
        Some("socks5_auth"),
    );
    for bad in [
        frame(3, Egress, 5, &[1, 0]),
        frame(3, Egress, 8, &[1, 5]),
        frame(3, Egress, 264, &[1, 5]),
        frame(3, Ingress, 3, &[1, 0]),
    ] {
        check(&auth, &[bad], &[], None);
    }
    // The refusal entry is specific to REP=5; a general server error is different.
    let refusal = Entry::new("socks5", "auth-connect-denied", 1080);
    facts[5] = frame(8, Ingress, 10, &[5, 1, 0, 1]);
    check(
        &refusal,
        &facts,
        &[
            OFFER,
            SELECT,
            "send_auth_request",
            "receive_auth_ok",
            CONNECT,
        ],
        None,
    );
}
