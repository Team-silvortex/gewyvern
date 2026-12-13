//! Passive, synthetic packet facts through the shipped package entry points.
use crate::control_fixture::{check, edit};
use crate::package_fixture::Entry;
use crate::support::{
    messages::{client_hello, sip, tcp},
    udp_message::datagram,
};
use gewyvern::ledger::{
    FactEnvelope,
    PacketDir::{self, Egress, Ingress},
};

fn mail(id: u64, dir: PacketDir, bytes: &[u8]) -> FactEnvelope {
    tcp(id, 42, 50000, 143, dir, bytes)
}

#[test]
fn imap_declared_sequence_accepts_renaming_but_not_a_split_socket() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let original = include_str!("../../protocols/imap/auth/main.gewy");
    let source = original
        .replace(":receive_banner", ":hello")
        .replace(":send_auth_request", ":ask")
        .replace(":receive_auth_ok", ":accepted");
    let run = |src: &str, port| {
        let binding = compile_str(src).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        session.ingest(edit(mail(3, Ingress, b"* OK ready\r\n"), |p| {
            p.local_port = Some(port)
        }));
        session.ingest(mail(4, Egress, b"tag.z-7 lOgIn "));
        session.ingest(mail(5, Ingress, b"tag.z-7 oK done\r\n"));
        session.into_export_bundle()
    };
    let result = run(&source, 50000);
    assert_eq!(result.protocol_ir.len(), 1);
    assert_eq!(result.protocol_ir, run(original, 50000).protocol_ir);
    assert_eq!(
        result.program_flows[0].stages[0].phase.as_deref(),
        Some("hello")
    );
    assert!(run(&source, 50001).protocol_ir.is_empty());
    assert!(compile_str(&source.replace("sequence :socket", "sequence :flow")).is_err());
    assert!(compile_str(&source.replace(":hello, :ask", ":ask, :hello")).is_err());
}

#[test]
fn imap_dynamic_tags_distinguish_login_and_selection() {
    let login = Entry::new("imap", "auth", 143);
    let denied = Entry::new("imap", "auth-denied", 143);
    let select = Entry::new("imap", "select", 143);
    for entry in [&login, &denied, &select] {
        check(entry, &[], &[], None);
        check(
            entry,
            &[
                mail(3, Ingress, b"* OK"),
                mail(4, Egress, b"A001 LOGIN"),
                mail(5, Ingress, b"A001 OK"),
            ],
            &[],
            None,
        );
    }
    let banner = mail(3, Ingress, b"* OK ready\r\n");
    let request = mail(4, Egress, b"tag.z-7 lOgIn ");
    let ok = mail(5, Ingress, b"tag.z-7 oK done\r\n");
    let no = mail(5, Ingress, b"tag.z-7 NO denied\r\n");
    let path = [banner.clone(), request.clone(), ok.clone()];
    let phases = ["receive_banner", "send_auth_request", "receive_auth_ok"];
    check(&login, &path, &phases, Some("imap_auth"));
    check(
        &login,
        &[
            edit(banner.clone(), |p| p.local_port = Some(50001)),
            request.clone(),
            ok.clone(),
        ],
        &phases,
        None,
    );
    check(&login, &[request.clone(), ok.clone()], &phases[1..], None);
    check(
        &denied,
        &[banner.clone(), request.clone(), no],
        &["receive_banner", "send_auth_request", "receive_auth_denied"],
        Some("imap_auth_denied"),
    );
    for wrong in [
        mail(5, Ingress, b"TAG.z-7 OK done\r\n"),
        mail(5, Ingress, b"tag.z-7 OKAY done\r\n"),
        edit(ok.clone(), |p| p.local_port = Some(50001)),
        edit(ok.clone(), |p| p.sk_cookie = Some(99)),
        edit(ok.clone(), |p| p.netns = 2),
    ] {
        check(
            &login,
            &[banner.clone(), request.clone(), wrong],
            &phases[..2],
            None,
        );
    }
    let mut facts = path.to_vec();
    facts.push(mail(6, Egress, b"other42 select "));
    facts.push(mail(7, Ingress, b"tag.z-7 OK duplicate\r\n"));
    let selected = [
        "receive_banner",
        "send_auth_request",
        "receive_auth_ok",
        "send_select",
        "receive_mailbox_selected",
    ];
    check(&select, &facts, &selected[..4], None);
    facts.push(mail(8, Ingress, b"other42 OK done\r\n"));
    let selected_report = check(&select, &facts, &selected, Some("imap_select"));
    let timer = selected_report.program_timing.unwrap();
    assert_eq!((timer.completed, timer.transitions.len()), (1, 4));
    assert_eq!(timer.transitions[0].from, "receive_banner");
    assert_eq!(timer.transitions[3].to, "receive_mailbox_selected");
    for idx in [3, 5] {
        facts[idx] = edit(facts[idx].clone(), |p| p.local_port = Some(50001));
    }
    check(&select, &facts, &selected, None);
}

#[test]
fn imap_reply_cannot_revive_a_superseded_tag() {
    let entry = Entry::new("imap", "auth", 143);
    for middle in [
        mail(5, Egress, b"X NOOP\r\n"),
        mail(5, Ingress, b"X NO denied\r\n"),
    ] {
        check(
            &entry,
            &[
                mail(3, Ingress, b"* OK ready\r\n"),
                mail(4, Egress, b"X LOGIN "),
                middle,
                mail(6, Ingress, b"X OK done\r\n"),
            ],
            &["receive_banner", "send_auth_request"],
            None,
        );
    }
}

fn signal(id: u64, dir: PacketDir, bytes: &[u8]) -> FactEnvelope {
    datagram(id, 42, dir, (53000, 5060), bytes)
}

#[test]
fn sip_success_needs_a_matching_transaction_and_final_200() {
    for (name, verb, phase, operation) in [
        ("register", "REGISTER", "send_register", "sip_register"),
        ("invite", "INVITE", "send_invite", "sip_invite"),
        ("bye", "BYE", "send_bye", "sip_bye"),
    ] {
        let entry = Entry::new("sip", name, 5060);
        let request = signal(3, Egress, &sip(verb, None));
        let ok = String::from_utf8(sip(verb, Some(200))).unwrap();
        let reply = signal(4, Ingress, ok.as_bytes());
        check(&entry, &[], &[], None);
        check(
            &entry,
            &[
                signal(3, Egress, &verb.as_bytes()[..3]),
                signal(4, Ingress, b"SIP/"),
            ],
            &[],
            None,
        );
        check(
            &entry,
            &[request.clone(), reply.clone()],
            &[phase, "receive_ok"],
            Some(operation),
        );
        check(
            &entry,
            &[
                signal(3, Ingress, ok.as_bytes()),
                signal(4, Egress, &sip(verb, None)),
            ],
            &["receive_ok", phase],
            None,
        );
        for status in [100, 180, 302, 403, 503, 603] {
            check(
                &entry,
                &[
                    request.clone(),
                    signal(4, Ingress, &sip(verb, Some(status))),
                ],
                &[phase],
                None,
            );
        }
        for other in [
            ok.replace("42 ", "43 "),
            ok.replace("sample@", "another@"),
            ok.replace("-fixture", "-another"),
        ] {
            check(
                &entry,
                &[request.clone(), signal(4, Ingress, other.as_bytes())],
                &[phase, "receive_ok"],
                None,
            );
        }
        for invalid in [
            ok.replace(verb, "OPTIONS"),
            ok.replace("z9hG4bK", "z9hG4bX"),
            ok.replace("CSeq:", "Call-ID: duplicate\r\nCSeq:"),
            ok.replace("Length: 0", "Length: 1"),
            ok.trim_end().to_string(),
        ] {
            check(
                &entry,
                &[request.clone(), signal(4, Ingress, invalid.as_bytes())],
                &[phase],
                None,
            );
        }
    }
}

#[test]
fn sip_standalone_response_is_not_transaction_success() {
    let response = Entry::new("sip", "response", 5060);
    let denied = Entry::new("sip", "denied", 5060);
    for entry in [&response, &denied] {
        check(entry, &[], &[], None);
        check(
            entry,
            &[signal(3, Ingress, b"SIP/2.0 403 Fixture\r\n\r\n")],
            &[],
            None,
        );
        check(
            entry,
            &[signal(3, Ingress, &sip("INVITE", Some(700)))],
            &[],
            None,
        );
    }
    for (code, phase) in [
        (180, None),
        (200, None),
        (403, Some("receive_4xx")),
        (503, Some("receive_5xx")),
        (603, Some("receive_6xx")),
    ] {
        let facts = [signal(3, Ingress, &sip("INVITE", Some(code)))];
        check(
            &response,
            &facts,
            &["receive_response"],
            Some("sip_response"),
        );
        let export = check(
            &denied,
            &facts,
            phase.as_slice(),
            phase.map(|_| "sip_denied"),
        );
        let flow = &export.program_flows[0];
        let expected = match code {
            403 => Some("client_error"),
            503 => Some("server_error"),
            603 => Some("global_failure"),
            _ => None,
        };
        assert_eq!(flow.outcome.as_ref().map(|o| o.terminal.as_str()), expected);
        if let Some(outcome) = &flow.outcome {
            assert_eq!(outcome.stages, [1, 2]);
            assert_eq!(flow.stages[1].phase.as_deref(), Some("resolve_peer"));
            assert_eq!(flow.stages[2].phase.as_deref(), phase);
        }
    }
}

#[test]
fn sip_branch_skips_missing_context_and_commits_only_the_first_response() {
    use gewyvern::export::ExportBundle;
    let mut session = Entry::new("sip", "denied", 5060).start();
    for (i, code) in [(1, 503), (2, 403)] {
        session.ingest(signal(i, Ingress, &sip("INVITE", Some(code))));
    }
    let export = session.into_export_bundle();
    let flow = &export.program_flows[0];
    let outcome = flow.outcome.as_ref().unwrap();
    assert_eq!(outcome.terminal, "server_error");
    let timer = export.program_timing.as_ref().unwrap();
    let terminals = &timer.branches.as_ref().unwrap().terminals;
    let server = &terminals["server_error"];
    assert_eq!(
        (server.observed, server.untimed, server.completed),
        (1, 1, 0)
    );
    assert!(server.total.is_none() && server.transitions.is_empty());
    assert_eq!(terminals["client_error"].observed, 0);
    assert_eq!(outcome.stages, [0]);
    assert_eq!(flow.stages.len(), 2);
    assert!(
        export
            .program_findings
            .iter()
            .all(|f| !matches!(f.phase.as_deref(), Some("resolve_peer" | "receive_6xx")))
    );
    assert_eq!(export.protocol_ir[0].operation, "sip_denied");
    let json = export.to_json();
    assert_eq!(
        ExportBundle::from_json(&json)
            .unwrap()
            .replay()
            .unwrap()
            .program_flows,
        export.program_flows
    );
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    for bad in [
        serde_json::json!([]),
        serde_json::json!([2]),
        serde_json::json!([0, 0]),
        serde_json::json!([1, 0]),
        // Valid indices, but a two-phase outcome cannot count as untimed.
        serde_json::json!([0, 1]),
    ] {
        value["program_flows"][0]["outcome"]["stages"] = bad;
        assert!(ExportBundle::from_json(&value.to_string()).is_err());
    }
}

#[test]
fn sip_branch_timing_separates_flows_recalculates_deadlines_and_validates_replay() {
    use gewyvern::export::ExportBundle;
    use std::time::{Duration, UNIX_EPOCH};
    let mut session = Entry::new("sip", "denied", 5060).start();
    let at = |ms| UNIX_EPOCH + Duration::from_millis(ms);
    let reply = |id, cookie, code, time| {
        let mut f = datagram(
            id,
            cookie,
            Ingress,
            (53000, 5060),
            &sip("INVITE", Some(code)),
        );
        f.ts = at(time);
        f
    };
    for (id, cookie) in [(1, 42), (2, 43), (3, 44)] {
        let mut f = crate::support::route_fact(id, cookie, 7);
        f.ts = at(100);
        session.ingest(f);
    }
    session.ingest(reply(4, 42, 403, 150));
    session.ingest(reply(5, 43, 503, 1100));
    session.freeze(at(1100));
    let exact = session.export_bundle().program_timing.unwrap();
    assert_eq!((exact.pending, exact.timed_out, exact.late), (1, 0, 0));
    session.freeze(at(1101));
    let waiting = session.export_bundle().program_timing.unwrap();
    let branches = waiting.branches.as_ref().unwrap();
    assert_eq!(waiting.timed_out, 1);
    let wait = &branches.waits["resolve_peer"];
    assert_eq!(wait.timed_out, 1);
    assert_eq!(
        wait.candidates,
        ["client_error", "global_failure", "server_error"]
    );
    assert!(branches.terminals.values().all(|t| t.timed_out == 0));
    session.ingest(reply(6, 44, 603, 1200));
    let export = session.into_export_bundle();
    let timer = export.program_timing.as_ref().unwrap();
    assert_eq!((timer.completed, timer.timed_out, timer.late), (3, 0, 1));
    assert!(timer.total.is_none() && timer.transitions.is_empty());
    let branches = timer.branches.as_ref().unwrap();
    assert!(branches.waits.is_empty());
    for (name, ns) in [
        ("client_error", 50_000_000),
        ("server_error", 1_000_000_000),
        ("global_failure", 1_100_000_000),
    ] {
        let terminal = &branches.terminals[name];
        assert_eq!(terminal.observed, 1);
        assert_eq!(terminal.total.as_ref().unwrap().p95_ns, ns);
        assert_eq!(terminal.transitions[0].elapsed, terminal.total);
        assert_eq!(terminal.late, usize::from(name == "global_failure"));
    }
    let json = export.to_json();
    let restored = ExportBundle::from_json(&json).unwrap().replay().unwrap();
    assert_eq!(restored.program_timing, export.program_timing);
    let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
    bad["program_timing"]["branches"]["terminals"]["server_error"]["total"]["samples"] = 2.into();
    assert!(ExportBundle::from_json(&bad.to_string()).is_err());
    let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
    bad["program_timing"]["timeout_ms"] = 2000.into();
    assert!(ExportBundle::from_json(&bad.to_string()).is_err());
    let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
    bad["program_flows"][0]["outcome"]["terminal"] = "unknown".into();
    assert!(ExportBundle::from_json(&bad.to_string()).is_err());
}

#[test]
fn branch_rejects_tied_conditions_and_does_not_replace_protocol_proof() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    let source = include_str!("../../protocols/sip/denied/main.gewy");
    let run = |src: &str, fact| {
        let binding = compile_str(src).unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        session.ingest(fact);
        session.into_export_bundle()
    };
    let conflict = run(
        &source.replace("remote_to_local:sip_5xx", "remote_to_local:sip_4xx"),
        signal(1, Ingress, &sip("INVITE", Some(403))),
    );
    assert_eq!(conflict.program_flows[0].stages.len(), 2);
    assert!(conflict.program_flows[0].outcome.is_none());
    assert!(conflict.protocol_ir.is_empty());
    let timing = conflict.program_timing.unwrap();
    assert_eq!(
        (timing.ambiguous, timing.timed_out, timing.completed),
        (1, 0, 0)
    );
    let context = run(
        &source.replace(
            "when :client_error, :resolve_peer, :receive_4xx",
            "when :local_only, :bind",
        ),
        crate::support::sock_lineage_fact(1, 42, 0, "control"),
    );
    assert_eq!(
        context.program_flows[0].outcome.as_ref().unwrap().terminal,
        "local_only"
    );
    assert!(context.protocol_ir.is_empty());
}

const LOG: &str = "<191>1 2026-10-02T10:20:30.123+08:00 node app - ID7 [sample] event";

#[test]
fn syslog_udp_requires_priority_and_a_recognizable_header() {
    let entry = Entry::new("syslog", "udp", 514);
    let udp = |bytes: &[u8]| datagram(3, 42, Egress, (52000, 514), bytes);
    check(&entry, &[], &[], None);
    for good in [LOG, "<0>1 - - - - - -", "<13>Feb  3 04:05:06 node event"] {
        check(
            &entry,
            &[udp(good.as_bytes())],
            &["send_syslog_message"],
            Some("syslog_udp_message"),
        );
    }
    for bad in [
        "<",
        "<13>",
        "<192>1 - - - - - -",
        "<01>1 - - - - - -",
        "<13>1 - host app",
        "<13>1 - host app - id [",
        "<0>1 2026-11-02T24:00:00Z - - - - -",
        "<13>Feb  3 04:62:06 node event",
    ] {
        check(&entry, &[udp(bad.as_bytes())], &[], None);
    }
}

#[test]
fn syslog_tcp_requires_one_counted_or_line_delimited_frame() {
    let entry = Entry::new("syslog", "tcp", 514);
    let frame = |s: &str| tcp(3, 42, 52000, 514, Egress, s.as_bytes());
    check(&entry, &[], &[], None);
    for good in [
        format!("{} {LOG}", LOG.len()),
        format!("{LOG}\n"),
        format!("{LOG}\r\n"),
    ] {
        check(
            &entry,
            &[frame(&good)],
            &["send_syslog_frame"],
            Some("syslog_tcp_message"),
        );
    }
    for bad in [
        LOG.to_string(),
        format!("{} {LOG}", LOG.len() + 1),
        format!("0{} {LOG}", LOG.len()),
        format!("{LOG}\n{LOG}\n"),
        "<13>\n".to_string(),
    ] {
        check(&entry, &[frame(&bad)], &[], None);
    }
}

#[test]
fn syslog_tls_is_only_a_client_hello_candidate() {
    let entry = Entry::new("syslog", "tls", 6514);
    let record = |b: &[u8]| tcp(3, 42, 52000, 6514, Egress, b);
    let hello = client_hello();
    check(&entry, &[], &[], None);
    check(
        &entry,
        &[record(&hello)],
        &["send_tls_client_hello"],
        Some("syslog_tls_transport"),
    );
    for bad in [&hello[..4], &hello[..49], LOG.as_bytes()] {
        check(&entry, &[record(bad)], &[], None);
    }
    for (i, value) in [(0, 23), (4, 44), (5, 2), (8, 40), (9, 2)] {
        let mut bad = hello.clone();
        bad[i] = value;
        check(&entry, &[record(&bad)], &[], None);
    }
    check(&entry, &[tcp(3, 42, 52000, 514, Egress, &hello)], &[], None);
}
