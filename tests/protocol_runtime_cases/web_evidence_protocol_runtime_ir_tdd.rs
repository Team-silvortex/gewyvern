//! Synthetic aligned facts through the public package and replay path.
use crate::control_fixture::{check, edit};
use crate::package_fixture::Entry;
use crate::support::{
    messages::{client_hello, tcp},
    web::{SWITCH, UPGRADE, auth, hello, hy2, relay},
};
use gewyvern::ledger::{
    FactEnvelope, FactKind,
    PacketDir::{self, Egress, Ingress},
    QuicFrameType::{ConnectionClose, Stream},
};

#[test]
fn https_connect_requires_a_well_framed_http_alpn_offer() {
    let entry = Entry::new("https", "connect", 443);
    let send = |bytes: &[u8]| tcp(3, 42, 54000, 443, Egress, bytes);
    check(&entry, &[], &[], None);
    for names in [b"\x02h2".as_slice(), b"\x08http/1.1", b"\x03foo\x02h2"] {
        let b = hello(names);
        check(
            &entry,
            &[send(&b)],
            &["send_client_hello"],
            Some("https_connect"),
        );
    }
    for bad in [
        client_hello(),
        hello(b"\x02h3"),
        hello(b"\x04xh2x"),
        hello(b"\x02h2\x04x"),
        hello(b"\x00\x02h2"),
    ] {
        check(&entry, &[send(&bad)], &[], None);
    }
    let good = hello(b"\x02h2");
    for i in [0, 4, 5, 8, 43, 45, 49, 51, 55, 57] {
        let mut bad = good.clone();
        bad[i] ^= 1;
        check(&entry, &[send(&bad)], &[], None);
    }
    for wrong in [
        tcp(3, 42, 54000, 443, Ingress, &good),
        tcp(3, 42, 54000, 80, Egress, &good),
        send(&good[..good.len() - 1]),
    ] {
        check(&entry, &[wrong], &[], None);
    }
}

fn web(id: u64, dir: PacketDir, bytes: &[u8]) -> FactEnvelope {
    tcp(id, 42, 54000, 80, dir, bytes)
}

#[test]
fn websocket_upgrade_needs_the_matching_challenge_not_just_get_and_101() {
    let entry = Entry::new("websocket", "upgrade", 80);
    let phases = ["send_upgrade_request", "receive_switching_protocols"];
    let request = web(3, Egress, UPGRADE);
    let response = web(4, Ingress, SWITCH);
    check(
        &entry,
        &[request.clone(), response.clone()],
        &phases,
        Some("websocket_upgrade"),
    );
    check(&entry, std::slice::from_ref(&response), &phases[1..], None);
    check(
        &entry,
        &[web(3, Ingress, SWITCH), web(4, Egress, UPGRADE)],
        &[phases[1], phases[0]],
        None,
    );
    check(
        &entry,
        &[
            web(3, Egress, b"GET / HTTP/1.1\r\n\r\n"),
            web(4, Ingress, b"HTTP/1.1 101 Switching Protocols\r\n\r\n"),
        ],
        &[],
        None,
    );
    let other = std::str::from_utf8(SWITCH).unwrap().replace("s3pP", "A3pP");
    for different in [
        web(4, Ingress, other.as_bytes()),
        edit(response.clone(), |p| p.local_port = Some(54001)),
    ] {
        check(&entry, &[request.clone(), different], &phases, None);
    }
    let s = std::str::from_utf8(UPGRADE).unwrap();
    for bad in [
        s.replace("13\r", "12\r"),
        s.replace("keep-alive, Upgrade", "upgrade-other"),
        s.replace("WebSocket\r", "h2c\r"),
        s.replace("dGhl", "!!hl"),
        s.replace("Host:", "Host: a\r\nHost:"),
        s.trim().to_string(),
    ] {
        check(
            &entry,
            &[web(3, Egress, bad.as_bytes()), response.clone()],
            &phases[1..],
            None,
        );
    }
}

#[test]
fn websocket_frame_and_close_distinguish_direction_length_and_mask() {
    let frame = Entry::new("websocket", "frame", 80);
    let close = Entry::new("websocket", "close", 80);
    for e in [&frame, &close] {
        check(e, &[], &[], None);
        for (dir, b) in [
            (Egress, &[0x81][..]),
            (Egress, &[0x82, 0]),
            (Ingress, &[0x81, 128, 1, 2, 3, 4]),
            (Ingress, &[0x41, 0]),
            (Ingress, &[0xc1, 0]),
            (Ingress, &[0x81, 1]),
            (Ingress, &[0x82, 126, 0, 1, 1]),
            (Ingress, &[0x88, 1, 1]),
            (Egress, &[0x88, 128]),
            (Ingress, &[8, 0]),
            (Ingress, &[0x88, 0, 0]),
        ] {
            check(e, &[web(3, dir, b)], &[], None);
        }
    }
    check(
        &frame,
        &[
            web(3, Egress, &[0x81, 129, 1, 2, 3, 4, 0x62]),
            web(4, Ingress, &[0x82, 2, 1, 2]),
        ],
        &["send_text_frame", "receive_binary_frame"],
        Some("websocket_frame"),
    );
    let mut long = vec![0x82, 254, 0, 126, 1, 2, 3, 4];
    long.resize(134, 0);
    check(
        &frame,
        &[web(3, Egress, &long), web(4, Ingress, &[0x81, 0])],
        &["send_binary_frame", "receive_text_frame"],
        Some("websocket_frame"),
    );
    for (first, second, terminal, phases) in [
        (
            Ingress,
            Egress,
            "inbound_close",
            ["receive_close", "send_close"],
        ),
        (
            Egress,
            Ingress,
            "outbound_close",
            ["send_close", "receive_close"],
        ),
    ] {
        let close_frame = |id, dir| match dir {
            Ingress => web(id, dir, &[0x88, 2, 3, 232]),
            Egress => web(id, dir, &[0x88, 128, 1, 2, 3, 4]),
        };
        let export = check(
            &close,
            &[close_frame(3, first), close_frame(4, second)],
            &phases,
            Some("websocket_close"),
        );
        let flow = &export.program_flows[0];
        let outcome = flow.outcome.as_ref().unwrap();
        assert_eq!(outcome.terminal, terminal);
        assert_eq!(outcome.stages, [2]);
        assert_eq!(flow.stages[2].phase.as_deref(), Some(phases[0]));
    }
    check(
        &close,
        &[web(3, Ingress, &[0x88, 2, 3, 232])],
        &["receive_close"],
        Some("websocket_close"),
    );
    long[0] = 0x88;
    check(&close, &[web(3, Egress, &long)], &[], None);
}

fn auth_pair() -> Vec<FactEnvelope> {
    vec![auth(3, 42, 50000, Egress), auth(4, 42, 50000, Ingress)]
}

fn patch(f: &mut FactEnvelope, offset: u16, value: u8) {
    let FactKind::QuicMeta(q) = &mut f.kind else {
        panic!()
    };
    q.payload_bytes.insert(offset, value);
}

const AUTH: &[&str] = &["send_auth_request_stream", "receive_auth_ok_stream"];

#[test]
fn hy2_auth_requires_a_redacted_http3_exchange_on_one_stream() {
    let entry = Entry::new("hy2", "auth", 443);
    check(&entry, &auth_pair(), AUTH, Some("hy2_auth"));
    let generic = |id, dir| hy2(id, 42, 50000, dir, Stream, &[]);
    check(
        &entry,
        &[generic(3, Egress), generic(4, Ingress)],
        &[],
        None,
    );
    check(
        &entry,
        &[
            crate::support::http3_stream_fact(3, 42, Egress, Some(50000), Some(443), 0, true),
            crate::support::http3_stream_fact(4, 42, Ingress, Some(50000), Some(443), 0, false),
        ],
        &[],
        None,
    );
    for bad in [auth(4, 42, 50001, Ingress), auth(4, 43, 50000, Ingress)] {
        check(&entry, &[auth(3, 42, 50000, Egress), bad], AUTH, None);
    }
    let mut pair = auth_pair();
    patch(&mut pair[1], 1, 8);
    check(&entry, &pair, AUTH, None);
    for (idx, offset, value) in [(0, 7, 0xd1), (0, 25, b'X'), (1, 11, b'0'), (1, 2, 31)] {
        let mut pair = auth_pair();
        patch(&mut pair[idx], offset, value);
        check(&entry, &pair, &[AUTH[1 - idx]], None);
    }
}

#[test]
fn hy2_relay_and_close_require_prior_auth_and_same_stream_or_session() {
    let close = |id| hy2(id, 42, 50000, Ingress, ConnectionClose, &[]);
    let base = Entry::new("hy2", "close", 443);
    check(&base, &auth_pair(), AUTH, None);
    let mut done = auth_pair();
    done.push(close(5));
    check(
        &base,
        &done,
        &[AUTH[0], AUTH[1], "receive_close"],
        Some("hy2_close_observation"),
    );
    for (name, closing, send, recv, operation, closed) in [
        (
            "tcp",
            "tcp-close",
            "send_tcp_request_stream",
            "receive_tcp_response_stream",
            "hy2_tcp_relay",
            "hy2_tcp_close_observation",
        ),
        (
            "udp",
            "udp-close",
            "send_udp_relay_datagram",
            "receive_udp_relay_datagram",
            "hy2_udp_relay",
            "hy2_udp_close_observation",
        ),
    ] {
        let udp = name == "udp";
        let entry = Entry::new("hy2", name, 443);
        let end = Entry::new("hy2", closing, 443);
        let phases = [AUTH[0], AUTH[1], send, recv, "receive_close"];
        let mut facts = auth_pair();
        facts.push(relay(5, 42, 50000, Egress, udp));
        facts.push(relay(6, 42, 50000, Ingress, udp));
        check(&entry, &facts[2..], &phases[2..4], None);
        check(&entry, &facts, &phases[..4], Some(operation));
        check(&end, &facts, &phases[..4], None);
        let mut early = auth_pair();
        early.extend([
            close(5),
            relay(6, 42, 50000, Egress, udp),
            relay(7, 42, 50000, Ingress, udp),
        ]);
        check(
            &end,
            &early,
            &[AUTH[0], AUTH[1], "receive_close", send, recv],
            None,
        );
        facts.push(close(7));
        check(&end, &facts, &phases, Some(closed));
        let mut malformed = facts.clone();
        patch(&mut malformed[2], if udp { 9 } else { 4 }, 2);
        check(&entry, &malformed, &[AUTH[0], AUTH[1], recv], None);
        if udp {
            let mut disabled = facts.clone();
            disabled[1] = hy2(
                4,
                42,
                50000,
                Ingress,
                Stream,
                b"\x0b\x04\x1e\x01\x1c\x00\x00\x5f\x09\x03233\x27\x05hysteria-udp\x05false",
            );
            check(&entry, &disabled, &phases[..4], None);
        } else {
            let mut reuse = facts.clone();
            patch(&mut reuse[2], 1, 4);
            patch(&mut reuse[3], 1, 4);
            check(&entry, &reuse, &phases[..4], None);
        }
        patch(&mut facts[3], if udp { 5 } else { 1 }, 12);
        check(&entry, &facts, &phases[..4], None);
        check(&end, &facts, &phases, None);
    }
}

#[test]
fn websocket_bounded_rounds_follow_the_same_socket_and_replay_actual_edges() {
    use gewyvern::dsl::compile_str;
    use gewyvern::export::ExportBundle;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    let source = include_str!("../../docs/examples/websocket-rounds.gewy");
    let run = |frames: &str| {
        let mut session = RuntimeSession::start(
            SessionConfig::for_binding(compile_str(source).unwrap()).unwrap(),
        )
        .unwrap();
        for (i, name) in frames.bytes().enumerate() {
            let id = (i + 1) as u64;
            let frame = match name {
                b's' => web(id, Egress, &[0x81, 128, 1, 2, 3, 4]),
                b'r' => web(id, Ingress, &[0x81, 0]),
                b'x' => edit(web(id, Ingress, &[0x81, 0]), |p| p.local_port = Some(60000)),
                b'i' => web(id, Ingress, &[0x82, 0]),
                b'o' => web(id, Egress, &[0x82, 128, 1, 2, 3, 4]),
                _ => unreachable!(),
            };
            session.ingest(frame);
        }
        session.into_export_bundle()
    };
    for (frames, name, count) in [
        ("srsrio", "inbound_binary", 2),
        ("srsrsro", "outbound_binary", 3),
    ] {
        let export = run(frames);
        assert_eq!(export.protocol_ir.len(), 1);
        let outcome = export.program_flows[0].outcome.as_ref().unwrap();
        assert_eq!(outcome.terminal, name);
        assert_eq!(outcome.stages, (0..=count * 2).collect::<Vec<_>>());
        assert_eq!(outcome.repeats[0].iterations, count);
        let timing = export.program_timing.as_ref().unwrap();
        assert!(timing.valid());
        let terminal = &timing.branches.as_ref().unwrap().terminals[name];
        assert_eq!(terminal.completed, 1);
        let rounds = terminal
            .transitions
            .iter()
            .find(|e| e.from == "send_text_frame" && e.to == "receive_text_frame")
            .unwrap();
        assert_eq!(rounds.elapsed.as_ref().unwrap().samples, count);
        let json = export.to_json();
        let replay = ExportBundle::from_json(&json).unwrap().replay().unwrap();
        assert_eq!(replay.program_flows, export.program_flows);
        assert_eq!(replay.program_timing, export.program_timing);
        let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
        bad["program_timing"]["branches"]["terminals"][name]["transitions"][0]["from"] =
            "not_observed".into();
        assert!(ExportBundle::from_json(&bad.to_string()).is_err());
        let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
        bad["program_flows"][0]["outcome"]["repeats"][0]["iterations"] = (5 - count).into();
        assert!(ExportBundle::from_json(&bad.to_string()).is_err());
        bad["program_flows"][0]["outcome"]["repeats"] = serde_json::json!([]);
        assert!(ExportBundle::from_json(&bad.to_string()).is_err());
    }
    // An unrelated endpoint cannot supply or interrupt this round.
    assert_eq!(run("srsxri").protocol_ir.len(), 1);
    for frames in ["sri", "sxsxi", "srsrsi", "srsrsrsri", "ssrsri"] {
        let export = run(frames);
        assert!(export.protocol_ir.is_empty(), "{frames}");
        assert!(export.program_flows.iter().all(|f| f.outcome.is_none()));
        let timing = export.program_timing.unwrap();
        assert_eq!(timing.timed_out, 0);
        assert!(timing.branches.unwrap().repeat_rejected > 0);
    }
}
