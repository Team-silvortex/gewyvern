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

const COAP_TRANSACTION: &str = "transaction :coalesce, overflow: :drain_known\n  |> key :local_port, :coap_message_id, :coap_token";

fn without_coap_transaction(source: &str) -> String {
    source
        .replace(&format!("|> {COAP_TRANSACTION}"), "")
        .replace("|> timing timeout_ms: 1000", "")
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
        let legacy = without_coap_transaction(&invalid);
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
    let legacy = without_coap_transaction(source);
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
        COAP_TRANSACTION,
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
fn coap_methods_time_each_token_and_exclude_retries_from_latency() {
    use std::time::{Duration, UNIX_EPOCH};
    for (name, method, status) in [
        ("get", 1, 0x45),
        ("post", 2, 0x41),
        ("put", 3, 0x44),
        ("delete", 4, 0x42),
    ] {
        let mut session = Entry::new("coap", name, 5683).start();
        let request = |i, token| coap(i, Egress, &[0x41, method, 0, 7, token]);
        let response = |i, token| coap(i, Ingress, &[0x61, status, 0, 7, token]);
        session.ingest(request(1, 1));
        session.ingest(request(2, 2));
        session.ingest(request(3, 2));
        session.ingest(request(4, 3));
        session.ingest(response(5, 4));
        session.ingest(response(6, 2));
        session.ingest(response(7, 3));
        session.ingest(response(8, 3));
        session.freeze(UNIX_EPOCH + Duration::from_millis(1011));
        let export = session.into_export_bundle();
        let t = export.program_timing.unwrap();
        assert_eq!(t.timeout_ms, 1000, "{name}");
        assert_eq!(
            (t.completed, t.coalesced, t.timed_out, t.pending),
            (1, 1, 1, 0),
            "{name}"
        );
        let d = t.total.unwrap();
        assert_eq!((d.samples, d.min_ns, d.max_ns), (1, 30_000_000, 30_000_000));
    }
}

#[test]
fn coap_capacity_drains_admitted_keys_without_timing_an_orphan_retry() {
    use gewyvern::dsl::compile_str;
    use gewyvern::export::ExportBundle;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let mut session = Entry::new("coap", "get", 5683).start();
    let mut index = 0;
    let mut send = |dir, id| {
        index += 1;
        let (header, code) = if dir == Egress {
            (0x41, 1)
        } else {
            (0x61, 0x45)
        };
        session.ingest(coap(index, dir, &[header, code, 0, id, id]));
    };
    for id in 1..=65 {
        send(Egress, id);
    }
    send(Ingress, 1);
    // A freed slot cannot establish whether 65 is a retry of the dropped request.
    send(Egress, 65);
    send(Ingress, 65);
    send(Egress, 2);
    for id in (2..=64).rev() {
        send(Ingress, id);
    }
    let export = session.into_export_bundle();
    assert_eq!(export.program_flows[0].stages.len(), 132);
    let timing = export.program_timing.as_ref().unwrap();
    assert!(timing.truncated);
    assert_eq!(
        (timing.completed, timing.coalesced, timing.pending),
        (63, 1, 0)
    );
    assert_eq!(export.protocol_ir.len(), 1);
    assert!(timing.total.is_none() && timing.transitions[0].elapsed.is_none());
    let src = include_str!("../../protocols/coap/get/main.gewy");
    let run = |source: &str| {
        let binding = compile_str(source).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        for fact in &export.facts {
            session.ingest(fact.clone());
        }
        session.into_export_bundle()
    };
    let untimed = src.replace("|> timing timeout_ms: 1000", "");
    let plain = run(&untimed);
    assert!(plain.program_timing.is_none());
    assert_eq!(plain.protocol_ir, export.protocol_ir);
    for policy in ["", ", overflow: :stop"] {
        let stopped = run(&src.replace(", overflow: :drain_known", policy));
        assert_eq!(stopped.program_flows, export.program_flows);
        assert!(stopped.protocol_ir.is_empty());
        let t = stopped.program_timing.unwrap();
        assert!(t.truncated && t.total.is_none());
        assert_eq!((t.completed, t.pending, t.timed_out), (0, 0, 0));
        let stopped = run(&untimed.replace(", overflow: :drain_known", policy));
        assert!(stopped.program_timing.is_none() && stopped.protocol_ir.is_empty());
    }
    let implicit = run(&without_coap_transaction(&untimed));
    assert!(implicit.protocol_ir.is_empty());
    let replay = ExportBundle::from_json(&export.to_json())
        .unwrap()
        .replay()
        .unwrap();
    assert_eq!(replay.program_timing, export.program_timing);
    assert_eq!(replay.protocol_ir, export.protocol_ir);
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
fn coap_key_distinguishes_empty_zero_and_leading_zero_tokens() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    let source = include_str!("../../protocols/coap/get/main.gewy");
    let default = source.replace("  |> key :local_port, :coap_message_id, :coap_token\n", "");
    let run = |src: &str| {
        let binding = compile_str(src).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        for (id, dir, bytes) in [
            (1, Egress, &[0x40, 1, 0, 7][..]),
            (2, Egress, &[0x41, 1, 0, 7, 0]),
            (3, Egress, &[0x42, 1, 0, 7, 0, 0]),
            (4, Ingress, &[0x62, 0x45, 0, 7, 0, 0]),
            (5, Ingress, &[0x60, 0x45, 0, 7]),
            (6, Ingress, &[0x61, 0x45, 0, 7, 0]),
        ] {
            session.ingest(coap(id, dir, bytes));
        }
        session.into_export_bundle()
    };
    let explicit = run(source);
    let implicit = run(&default);
    assert_eq!(explicit.protocol_ir, implicit.protocol_ir);
    assert_eq!(explicit.attach_plan, implicit.attach_plan);
    assert_eq!(explicit.fragment_params, implicit.fragment_params);
    assert_eq!(explicit.program_timing, implicit.program_timing);
    let timing = explicit.program_timing.unwrap();
    assert_eq!(
        (timing.completed, timing.pending, timing.coalesced),
        (3, 0, 0)
    );
    assert_eq!(timing.total.unwrap().samples, 3);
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
fn tftp_optional_remote_port_refines_matching_without_changing_observations() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    let src = include_str!("../../protocols/tftp/read/main.gewy");
    let strict = src.replace("key :local_port", "key :remote_port, :local_port");
    let run = |src: &str, port| {
        let binding = compile_str(src).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        session.ingest(tftp(1, 42, Egress, 1));
        session.ingest(edit(tftp(2, 42, Ingress, 3), |p| {
            p.remote_port = Some(port)
        }));
        session.into_export_bundle()
    };
    let ordinary = run(src, 31001);
    let other_port = run(&strict, 31001);
    let same_port = run(&strict, 69);
    assert_eq!(ordinary.program_flows, other_port.program_flows);
    assert_eq!(ordinary.protocol_ir.len(), 1);
    assert_eq!(same_port.protocol_ir, ordinary.protocol_ir);
    assert_eq!(same_port.program_timing, ordinary.program_timing);
    assert!(other_port.protocol_ir.is_empty());
    let timing = other_port.program_timing.unwrap();
    assert_eq!((timing.completed, timing.pending), (0, 1));
    assert!(
        run(&strict.replace("|> timing timeout_ms: 1000", ""), 31001)
            .protocol_ir
            .is_empty()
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

#[test]
fn coap_partition_completes_interleaved_keys_without_crossing_evidence() {
    use gewyvern::dsl::compile_str;
    use gewyvern::export::ExportBundle;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    let source = include_str!("../../docs/examples/coap-message-id.gewy").replace(
        "branch :socket",
        "branch :socket\n  |> partition :coap_message_id",
    );
    let run = |rows: &[(PacketDir, u8, u8)]| {
        let mut session = RuntimeSession::start(
            SessionConfig::for_binding(compile_str(&source).unwrap()).unwrap(),
        )
        .unwrap();
        for (i, &(dir, id, tag)) in rows.iter().enumerate() {
            let (header, code) = if dir == Egress {
                (0x41, 1)
            } else {
                (0x61, 0x45)
            };
            session.ingest(coap(i as u64 + 1, dir, &[header, code, 0xD3, id, tag]));
        }
        session.into_export_bundle()
    };
    let a = (Egress, 1, 1);
    let b = (Egress, 2, 1);
    let ra = (Ingress, 1, 1);
    let rb = (Ingress, 2, 1);
    let partial = run(&[a, b, rb]);
    let t = partial.program_timing.unwrap();
    assert_eq!((t.completed, t.pending), (1, 1));
    let complete = run(&[a, b, rb, rb, ra]);
    assert_eq!(complete.protocol_ir.len(), 1);
    assert_eq!(complete.program_flows.len(), 1);
    let flow = &complete.program_flows[0];
    assert!(flow.outcome.is_none());
    let paths = flow.branch_outcomes();
    assert_eq!(paths.len(), 2);
    assert_eq!(paths[0].stages, [1, 2]);
    assert_eq!(paths[1].stages, [0, 4]);
    let t = complete.program_timing.as_ref().unwrap();
    assert_eq!((t.completed, t.pending), (2, 0));
    let stats = t.branches.as_ref().unwrap();
    let times = stats.terminals["same_id"].total.as_ref().unwrap();
    assert_eq!((times.min_ns, times.max_ns), (10_000_000, 40_000_000));
    let json = complete.to_json();
    let replay = ExportBundle::from_json(&json).unwrap().replay().unwrap();
    assert_eq!(complete.program_flows, replay.program_flows);
    assert_eq!(complete.program_timing, replay.program_timing);
    let mut altered: serde_json::Value = serde_json::from_str(&json).unwrap();
    let batch = &altered["program_flows"][0]["partitions"];
    assert!(!batch.to_string().contains("coap_message_id"));
    altered["program_flows"][0]["partitions"]["truncated"] = true.into();
    assert!(ExportBundle::from_json(&altered.to_string()).is_err());
    altered["program_flows"][0]["partitions"]["truncated"] = false.into();
    altered["program_flows"][0]["partitions"]["outcomes"][1]["stages"][0] = 1.into();
    assert!(ExportBundle::from_json(&altered.to_string()).is_err());

    let overlap = run(&[a, b, a, ra, rb]);
    let t = overlap.program_timing.unwrap();
    assert_eq!((t.completed, t.ambiguous, t.pending), (1, 1, 0));
    assert_eq!(overlap.program_flows[0].branch_outcomes()[0].stages, [1, 4]);
    // The first reply has a different exchange key. The later, matching reply
    // must not combine the first request with a second partition outcome.
    let crossed = run(&[a, (Ingress, 1, 2), (Egress, 1, 3), ra]);
    assert_eq!(crossed.program_flows[0].branch_outcomes().len(), 2);
    assert!(crossed.protocol_ir.is_empty());
}

#[test]
fn coap_field_guard_cannot_borrow_another_exchanges_proof() {
    use gewyvern::dsl::compile_str;
    use gewyvern::export::ExportBundle;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let src = include_str!("../../docs/examples/coap-message-id.gewy");
    let run = |src: &str, rows: &[(PacketDir, u16, u8)]| {
        let binding = compile_str(src).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        for (index, &(dir, mid, tag)) in rows.iter().enumerate() {
            let [hi, lo] = mid.to_be_bytes();
            let (header, code) = if dir == Egress {
                (0x41, 1)
            } else {
                (0x61, 0x45)
            };
            session.ingest(coap(index as u64 + 1, dir, &[header, code, hi, lo, tag]));
        }
        session.into_export_bundle()
    };
    let a = 54123;
    let b = 54124;
    let ask = (Egress, a, 1);
    let reply = (Ingress, a, 1);
    let wrong = (Ingress, b, 1);
    let other = (Egress, b, 1);
    let open = run(src, &[ask, other, wrong]);
    assert!(open.program_flows[0].outcome.is_none());
    assert!(open.protocol_ir.is_empty());
    let timing = open.program_timing.unwrap();
    assert_eq!((timing.pending, timing.completed), (1, 0));
    assert_eq!(timing.branches.unwrap().comparison_missed, 1);
    let matched = run(src, &[ask, other, wrong, reply]);
    assert_eq!(matched.protocol_ir.len(), 1);
    let outcome = matched.program_flows[0].outcome.as_ref().unwrap();
    assert_eq!(outcome.stages, [0, 3]);
    let timing = matched.program_timing.as_ref().unwrap();
    assert_eq!(
        timing.branches.as_ref().unwrap().terminals["same_id"]
            .total
            .as_ref()
            .unwrap()
            .min_ns,
        30_000_000
    );
    for json in [
        serde_json::to_string(outcome).unwrap(),
        serde_json::to_string(timing).unwrap(),
    ] {
        assert!(!json.contains("54123") && !json.contains("54124") && !json.contains("mid"));
    }
    let saved = ExportBundle::from_json(&matched.to_json())
        .unwrap()
        .replay()
        .unwrap();
    assert_eq!(saved.program_flows, matched.program_flows);
    assert_eq!(saved.program_timing, matched.program_timing);
    for rows in [
        vec![ask, (Ingress, a, 2)],
        vec![ask, (Ingress, a, 2), other, wrong],
        vec![ask, other, wrong, (Ingress, a, 2)],
        vec![ask, (Ingress, a, 2), reply],
    ] {
        let export = run(src, &rows);
        assert!(export.program_flows[0].outcome.is_some());
        assert!(export.protocol_ir.is_empty(), "{rows:?}");
    }
    let not_equal = src.replace(":eq, :mid", ":ne, :mid");
    let different = run(&not_equal, &[ask, other, wrong]);
    assert_eq!(
        different.program_flows[0].outcome.as_ref().unwrap().stages,
        [0, 2]
    );
    assert!(different.protocol_ir.is_empty());
    let ports = src.replace(":coap_message_id,", ":remote_port,");
    assert_eq!(run(&ports, &[ask, reply]).protocol_ir.len(), 1);
    let bytes = src
        .replace(":coap_message_id,", ":packet_len,")
        .replace(":eq, :mid", ":ge, :mid");
    assert_eq!(run(&bytes, &[ask, reply]).protocol_ir.len(), 1);
}
