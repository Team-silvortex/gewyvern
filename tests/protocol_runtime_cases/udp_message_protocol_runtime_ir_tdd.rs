//! Local packet facts only. The registry, runtime, export and JSON replay
//! all see the same synthetic observations; no network endpoint is opened.
use crate::control_fixture::{check, edit};
use crate::package_fixture::Entry;
use crate::support::udp_message::{NOTIFY, RESPONSE, SEARCH, datagram, ssdp, tftp};
use gewyvern::ledger::{
    FactEnvelope,
    PacketDir::{self, Egress, Ingress},
};

fn coap(id: u64, dir: PacketDir, msg: &[u8]) -> FactEnvelope {
    datagram(id, 42, dir, (49000, 5683), msg)
}

#[test]
fn udp_message_context_and_legacy_prefixes_are_not_exchange_evidence() {
    for (family, name, port, prefix) in [
        ("coap", "get", 5683, &[0x40, 1][..]),
        ("coap", "post", 5683, &[0x40, 2]),
        ("coap", "put", 5683, &[0x40, 3]),
        ("coap", "delete", 5683, &[0x40, 4]),
        ("ssdp", "discovery", 1900, b"M-SE"),
        ("ssdp", "notify", 1900, b"NOTI"),
        ("tftp", "read", 69, &[0, 1]),
        ("tftp", "write", 69, &[0, 2]),
        ("tftp", "error", 69, &[0, 1]),
    ] {
        let entry = Entry::new(family, name, port);
        check(&entry, &[], &[], None);
        check(
            &entry,
            &[datagram(3, 42, Egress, (49000, port), prefix)],
            &[],
            None,
        );
    }
}

#[test]
fn udp_pairing_uses_declared_roles_not_conventional_phase_names() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let source = include_str!("../../protocols/coap/get/main.gewy")
        .replace("phase: :send_request", "phase: :ask")
        .replace("phase: :receive_response", "phase: :answer");
    let run = |source: &str, token: u8| {
        let binding = compile_str(source).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        session.ingest(coap(3, Egress, &[0x41, 1, 0, 2, 7]));
        session.ingest(coap(4, Ingress, &[0x61, 0x45, 0, 2, token]));
        session.into_export_bundle()
    };
    let paired = run(&source, 7);
    assert_eq!(paired.protocol_ir.len(), 1);
    assert_eq!(paired.protocol_ir[0].operation, "coap_get");
    let names: Vec<_> = paired.program_flows[0]
        .stages
        .iter()
        .filter_map(|stage| stage.phase.as_deref())
        .collect();
    assert_eq!(names, ["ask", "answer"]);
    assert!(run(&source, 8).protocol_ir.is_empty());
    let partial = source
        .lines()
        .filter(|line| !line.contains("phase: :answer"))
        .collect::<Vec<_>>()
        .join("\n");
    let different_scope = source.replace(
        "mod: $module_name, phase: :answer",
        "mod: :other, phase: :answer",
    );
    let collision = source.replace("phase: :resolve_upstream", "phase: :ask");
    for invalid in [partial, different_scope, collision] {
        assert!(compile_str(&invalid).is_err());
        // Sources without an explicit contract still export incomplete stages.
        let legacy = invalid
            .replace("|> transaction :coalesce", "")
            .replace("|> timing timeout_ms: 1000", "");
        let result = run(&legacy, 7);
        assert!(!result.program_flows[0].stages.is_empty());
        assert!(result.protocol_ir.is_empty());
    }
}

#[test]
fn declared_retry_policy_changes_only_overlapping_requests() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let source = include_str!("../../protocols/coap/get/main.gewy");
    let strict = source.replace("transaction :coalesce", "transaction :ambiguous");
    let legacy = source
        .replace("|> transaction :coalesce", "")
        .replace("|> timing timeout_ms: 1000", "");
    let run = |source: &str, retry: bool, independent: bool| {
        let binding = compile_str(source).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        session.ingest(coap(3, Egress, &[0x41, 1, 0, 2, 7]));
        if retry {
            session.ingest(coap(4, Egress, &[0x41, 1, 0, 2, 7]));
        }
        session.ingest(coap(5, Ingress, &[0x61, 0x45, 0, 2, 7]));
        if independent {
            session.ingest(coap(6, Egress, &[0x41, 1, 0, 3, 8]));
            session.ingest(coap(7, Ingress, &[0x61, 0x45, 0, 3, 8]));
        }
        session.into_export_bundle()
    };
    let combined = run(source, true, false);
    assert_eq!(combined.protocol_ir.len(), 1);
    assert_eq!(combined.protocol_ir, run(&legacy, true, false).protocol_ir);
    let blocked = run(&strict, true, false);
    assert_eq!(combined.program_flows, blocked.program_flows);
    assert!(blocked.protocol_ir.is_empty());
    let mixed = run(&strict, true, true).program_timing.unwrap();
    assert_eq!(
        (mixed.ambiguous, mixed.completed, mixed.timed_out),
        (1, 1, 0)
    );
    let retried = combined.program_timing.unwrap();
    assert_eq!(
        (retried.coalesced, retried.completed, retried.total),
        (1, 0, None)
    );
    assert_eq!(run(&strict, false, false).protocol_ir.len(), 1);
    assert_eq!(run(&strict, true, true).protocol_ir.len(), 1);
    let forward = source.replace(
        "transaction :coalesce",
        "sequence :flow, :send_request, :receive_response",
    );
    let reversed = forward.replace(
        ":send_request, :receive_response",
        ":receive_response, :send_request",
    );
    assert_eq!(run(&forward, false, false).protocol_ir.len(), 1);
    assert!(run(&reversed, false, false).protocol_ir.is_empty());
}

#[test]
fn timed_coap_uses_keys_and_freeze_horizon_not_admission_cutoff() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    use std::time::{Duration, UNIX_EPOCH};
    let src = include_str!("../../protocols/coap/get/main.gewy");
    let mut session =
        RuntimeSession::start(SessionConfig::for_binding(compile_str(src).unwrap()).unwrap())
            .unwrap();
    let base = UNIX_EPOCH + Duration::from_secs(100);
    let packet = |id, time, dir, token| {
        let msg = if dir == Egress {
            [0x41, 1, 0, 2, token]
        } else {
            [0x61, 0x45, 0, 2, token]
        };
        let mut f = coap(id, dir, &msg);
        f.ts = base + Duration::from_millis(time);
        f
    };
    session.ingest(packet(1, 0, Egress, 1));
    session.ingest(packet(2, 50, Egress, 2));
    session.ingest(packet(3, 60, Ingress, 2));
    session.ingest(packet(4, 80, Ingress, 9));
    let open = session.export_bundle().program_timing.unwrap();
    assert_eq!((open.completed, open.pending, open.timed_out), (1, 1, 0));
    assert_eq!(open.total.unwrap().max_ns, 10_000_000);
    session.freeze(base + Duration::from_millis(1000));
    let exact = session.export_bundle().program_timing.unwrap();
    assert_eq!((exact.pending, exact.timed_out), (1, 0));
    session.freeze(base + Duration::from_millis(1001));
    let elapsed = session.export_bundle().program_timing.unwrap();
    assert_eq!((elapsed.pending, elapsed.timed_out), (0, 1));
    session.ingest(packet(5, 1202, Ingress, 1));
    assert_eq!(session.export_bundle().program_timing.unwrap().timed_out, 1);
    session.ingest(packet(6, 1201, Ingress, 1));
    let export = session.into_export_bundle();
    let timing = export.program_timing.as_ref().unwrap();
    assert_eq!((timing.completed, timing.late, timing.timed_out), (2, 1, 0));
    let total = timing.total.as_ref().unwrap();
    assert_eq!((total.p50_ns, total.p95_ns), (10_000_000, 1_201_000_000));
    assert_eq!(timing.transitions[0].elapsed, timing.total);
    let saved = export.to_json();
    let restored = gewyvern::export::ExportBundle::from_json(&saved).unwrap();
    assert_eq!(
        restored.replay().unwrap().program_timing,
        export.program_timing
    );
    let bad = saved.replace("\"late\":1", "\"late\":3");
    assert!(gewyvern::export::ExportBundle::from_json(&bad).is_err());
}

#[test]
fn udp_single_direction_uses_a_unique_declared_phase_not_its_spelling() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let source = include_str!("../../protocols/ssdp/notify/main.gewy")
        .replace("phase: :send_notify", "phase: :publish");
    let run = |source: &str| {
        let binding = compile_str(source).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        session.ingest(ssdp(3, 42, Egress, NOTIFY));
        session.into_export_bundle()
    };
    let observed = run(&source);
    assert_eq!(observed.protocol_ir.len(), 1);
    assert_eq!(observed.protocol_ir[0].operation, "ssdp_notify");
    let collision = source.replace("phase: :resolve_multicast", "phase: :publish");
    assert!(run(&collision).protocol_ir.is_empty());
}

#[test]
fn coap_piggybacked_ack_needs_both_message_id_and_exact_token() {
    for (name, method, result, phase, op) in [
        ("get", 1, 0x45, "receive_response", "coap_get"),
        ("post", 2, 0x41, "receive_created", "coap_post"),
        ("put", 3, 0x44, "receive_changed", "coap_put"),
        ("delete", 4, 0x42, "receive_deleted", "coap_delete"),
    ] {
        let entry = Entry::new("coap", name, 5683);
        let request = coap(3, Egress, &[0x42, method, 0x12, 0x34, 7, 0, 0xb1, b'x']);
        let reply = coap(5, Ingress, &[0x62, result, 0x12, 0x34, 7, 0]);
        let other = coap(4, Ingress, &[0x62, result, 0x12, 0x34, 7, 1]);
        check(&entry, std::slice::from_ref(&reply), &[phase], None);
        for mismatch in [
            other.clone(),
            coap(4, Ingress, &[0x62, result, 0x12, 0x35, 7, 0]),
            coap(4, Ingress, &[0x61, result, 0x12, 0x34, 7]),
            edit(reply.clone(), |p| p.local_port = Some(49001)),
            edit(reply.clone(), |p| p.sk_cookie = Some(43)),
        ] {
            check(
                &entry,
                &[request.clone(), mismatch],
                &["send_request", phase],
                None,
            );
        }
        check(
            &entry,
            &[request, other, reply],
            &["send_request", phase, phase],
            Some(op),
        );
    }
}

#[test]
fn coap_checks_token_option_extensions_and_nonempty_payload_after_marker() {
    let entry = Entry::new("coap", "get", 5683);
    for bad in [
        &[0x80, 1, 0, 1][..],
        &[0x50, 1, 0, 1],
        &[0x49, 1, 0, 1, 0, 1, 2, 3, 4, 5, 6, 7, 8],
        &[0x42, 1, 0, 1, 0],
        &[0x40, 1, 0, 1, 0xff],
        &[0x40, 1, 0, 1, 0xf1, 0],
        &[0x40, 1, 0, 1, 0x1f],
        &[0x40, 1, 0, 1, 0xd1],
        &[0x40, 1, 0, 1, 0x1e, 0],
        &[0x40, 1, 0, 1, 0xb2, 0],
        &[0x40, 1, 0, 1, 0xe0, 255, 255],
    ] {
        check(&entry, &[coap(3, Egress, bad)], &[], None);
    }
    let req = coap(3, Egress, &[0x40, 1, 0, 1, 0xd0, 0, 0xe0, 0, 0]);
    let ack = coap(4, Ingress, &[0x60, 0x45, 0, 1, 0xff]);
    check(&entry, std::slice::from_ref(&ack), &[], None);
    let with_payload = edit(ack, |p| p.tot_len += 100);
    check(
        &entry,
        &[req, with_payload],
        &["send_request", "receive_response"],
        Some("coap_get"),
    );
    let incomplete = edit(coap(3, Egress, &[0x40, 1, 0, 1]), |p| p.tot_len += 1);
    check(&entry, &[incomplete], &[], None);
}

#[test]
fn ssdp_discovery_matches_search_target_not_just_an_http_prefix() {
    let entry = Entry::new("ssdp", "discovery", 1900);
    let req = ssdp(3, 42, Egress, SEARCH);
    let reply = ssdp(5, 42, Ingress, RESPONSE);
    let other = ssdp(
        4,
        42,
        Ingress,
        b"HTTP/1.1 200 OK\r\nsT: uuid:other\r\nUsn: uuid:other\r\n\r\n",
    );
    check(
        &entry,
        &[req.clone(), other.clone()],
        &["send_search", "receive_response"],
        None,
    );
    check(
        &entry,
        &[req.clone(), other.clone(), reply.clone()],
        &["send_search", "receive_response", "receive_response"],
        Some("ssdp_discovery"),
    );
    let all=ssdp(3,42,Egress,b"M-SEARCH * HTTP/1.1\r\nhost:239.255.255.250:1900\r\nman: \"ssdp:discover\"\r\nmx:1\r\nst:ssdp:all\r\n\r\n");
    check(
        &entry,
        &[all, other],
        &["send_search", "receive_response"],
        Some("ssdp_discovery"),
    );
    let wrong_socket = edit(reply, |p| p.sk_cookie = Some(44));
    check(
        &entry,
        &[req, wrong_socket],
        &["send_search", "receive_response"],
        None,
    );
    check(
        &entry,
        &[ssdp(3, 42, Ingress, RESPONSE), ssdp(4, 42, Egress, SEARCH)],
        &["receive_response", "send_search"],
        None,
    );
}

#[test]
fn ssdp_requires_complete_unique_identifying_fields_and_direction() {
    let discovery = Entry::new("ssdp", "discovery", 1900);
    let notify = Entry::new("ssdp", "notify", 1900);
    check(
        &notify,
        &[ssdp(3, 42, Egress, NOTIFY)],
        &["send_notify"],
        Some("ssdp_notify"),
    );
    let alter = |src: &[u8], before: &str, after: &str, dir| {
        let text = std::str::from_utf8(src).unwrap().replace(before, after);
        ssdp(3, 42, dir, text.as_bytes())
    };
    for bad in [
        ssdp(3, 42, Ingress, NOTIFY),
        ssdp(3, 42, Egress, SEARCH),
        alter(NOTIFY, "byebye", "unknown", Egress),
        alter(NOTIFY, "NT:", "Other:", Egress),
        alter(NOTIFY, "USN:", "Test:", Egress),
        alter(NOTIFY, "NOTIFY *", "NOTIFY /", Egress),
        alter(NOTIFY, "239.255.255.250", "192.0.2.1", Egress),
    ] {
        check(&notify, &[bad], &[], None);
    }
    for bad in [
        ssdp(
            3,
            42,
            Ingress,
            b"HTTP/1.1 200 OK\r\nServer: fixture\r\n\r\n",
        ),
        ssdp(3, 42, Egress, &SEARCH[..SEARCH.len() - 2]),
        alter(SEARCH, "MX: 2", "MX: 0", Egress),
        alter(SEARCH, "ssdp:discover", "other", Egress),
        alter(SEARCH, "ST:", "ST: ssdp:all\r\nst:", Egress),
        alter(RESPONSE, "200 OK", "404 Not Found", Ingress),
        alter(RESPONSE, "USN:", "X-USN:", Ingress),
        alter(RESPONSE, "::upnp:rootdevice", "::urn:other", Ingress),
        alter(SEARCH, "239.255.255.250", "[FF02::C]", Egress),
        edit(ssdp(3, 42, Ingress, RESPONSE), |p| p.tot_len += 1),
        edit(ssdp(3, 42, Egress, SEARCH), |p| p.remote_port = Some(80)),
        edit(ssdp(3, 42, Egress, SEARCH), |p| p.payload_prefix4 = Some(0)),
    ] {
        check(&discovery, &[bad], &[], None);
    }
}

#[test]
fn ssdp_ipv6_host_and_complete_sample_boundary_are_explicit() {
    let entry = Entry::new("ssdp", "notify", 1900);
    let ipv6 = std::str::from_utf8(NOTIFY)
        .unwrap()
        .replace("239.255.255.250", "[FF02::C]")
        .replace("ssdp:byebye", "ssdp:alive");
    let sized = |len: usize| {
        let mut msg = ipv6.strip_suffix("\r\n").unwrap().as_bytes().to_vec();
        msg.extend(b"X-Test: ");
        msg.resize(len - 4, b'x');
        msg.extend(b"\r\n\r\n");
        edit(ssdp(3, 42, Egress, &msg), |p| {
            p.l3_proto = 0x86dd;
            p.tot_len += 20;
        })
    };
    check(&entry, &[sized(512)], &["send_notify"], Some("ssdp_notify"));
    check(&entry, &[sized(513)], &[], None);
    check(
        &entry,
        &[edit(sized(512), |p| {
            p.payload_bytes.retain(|&offset, _| offset < 128)
        })],
        &[],
        None,
    );
}

#[test]
fn tftp_server_tid_can_change_but_client_socket_and_initial_block_must_match() {
    for (name, opcode, reply_opcode, request_phase, reply_phase, op) in [
        (
            "read",
            1,
            3,
            "send_read_request",
            "receive_data",
            "tftp_read",
        ),
        (
            "write",
            2,
            4,
            "send_write_request",
            "receive_ack",
            "tftp_write",
        ),
        (
            "error",
            1,
            5,
            "send_read_request",
            "receive_error",
            "tftp_error",
        ),
    ] {
        let entry = Entry::new("tftp", name, 69);
        let request = tftp(3, 42, Egress, opcode);
        let reply = tftp(5, 42, Ingress, reply_opcode);
        check(&entry, std::slice::from_ref(&reply), &[reply_phase], None);
        for other in [
            edit(reply.clone(), |p| p.sk_cookie = Some(43)),
            edit(reply.clone(), |p| p.local_port = Some(58001)),
            edit(reply.clone(), |p| p.netns = 2),
        ] {
            check(
                &entry,
                &[request.clone(), other],
                &[request_phase, reply_phase],
                None,
            );
        }
        check(
            &entry,
            &[request.clone(), reply.clone()],
            &[request_phase, reply_phase],
            Some(op),
        );
        check(
            &entry,
            &[request, tftp(4, 42, Egress, opcode), reply],
            &[request_phase, request_phase, reply_phase],
            None,
        );
    }
}

#[test]
fn tftp_checks_mode_terminators_first_block_and_base_packet_sizes() {
    let read = Entry::new("tftp", "read", 69);
    let write = Entry::new("tftp", "write", 69);
    let error = Entry::new("tftp", "error", 69);
    let send = |msg: &[u8]| datagram(3, 42, Egress, (58000, 69), msg);
    let receive = |msg: &[u8]| datagram(4, 42, Ingress, (58000, 32001), msg);
    for msg in [
        b"\0\x01\0octet\0".as_slice(),
        b"\0\x01x\0foo\0",
        b"\0\x01x\0octet",
        b"\0\x01x\0octet\0x\0",
    ] {
        check(&read, &[send(msg)], &[], None);
    }
    for size in [0, 512] {
        let data = edit(receive(&[0, 3, 0, 1]), |p| p.tot_len += size);
        check(
            &read,
            &[send(b"\0\x01x\0OctET\0"), data],
            &["send_read_request", "receive_data"],
            Some("tftp_read"),
        );
    }
    for bad in [
        receive(&[0, 3, 0, 2]),
        edit(receive(&[0, 3, 0, 1]), |p| p.tot_len += 513),
        edit(tftp(3, 42, Egress, 1), |p| p.remote_port = Some(31001)),
        edit(tftp(4, 42, Ingress, 3), |p| p.remote_port = Some(0)),
    ] {
        check(&read, &[bad], &[], None);
    }
    for msg in [&[0, 4, 0, 1][..], &[0, 4, 0, 0, 0]] {
        check(&write, &[receive(msg)], &[], None);
    }
    for msg in [
        b"\0\x05\0\x08bad\0".as_slice(),
        b"\0\x05\0\x01bad",
        b"\0\x05\0\x01a\0b\0",
    ] {
        check(&error, &[receive(msg)], &[], None);
    }
}
