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
    let stopped = stopped.program_timing.unwrap();
    assert!(stopped.truncated && stopped.valid());
    assert!(stopped.replies.unwrap().follow.unwrap().truncated);
    assert_eq!((stopped.completed, stopped.pending), (0, 0));
    let timing = drained.program_timing.unwrap();
    assert!(timing.truncated && timing.valid());
    assert_eq!(
        (timing.completed, timing.ambiguous, timing.pending),
        (1, 1, 61)
    );
    let replies = timing.replies.unwrap();
    assert_eq!(replies.consumed, 1);
    assert!(replies.follow.as_ref().unwrap().truncated);
    assert!(replies.terminals.iter().all(|t| t.total.is_none()));
    for id in [1, 2, 65] {
        assert!(run(&drain, id).protocol_ir.is_empty(), "identifier {id}");
    }
}

#[test]
fn reply_selection_is_a_program_choice_not_a_packet_or_stage_filter() {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    for (source, facts) in [
        (
            include_str!("../../protocols/radius/access/main.gewy"),
            [r(1, Egress, 1, 42), r(2, Ingress, 2, 42)],
        ),
        (
            include_str!("../../protocols/kerberos/as-error/main.gewy"),
            [k(1, Egress, 0x6a), k(2, Ingress, 0x7e)],
        ),
    ] {
        let run = |src: &str| {
            let binding = compile_str(src).unwrap();
            let mut session =
                RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
            for fact in &facts {
                session.ingest(fact.clone());
            }
            session.into_export_bundle()
        };
        let declared = run(source);
        let fallback = run(&source
            .lines()
            .filter(|line| !line.contains("|> reply ") && !line.contains("|> follow "))
            .collect::<Vec<_>>()
            .join("\n"));
        let suppressed = run(&source.replace(":complete", ":consume"));
        assert_eq!(declared.protocol_ir.len(), 1);
        assert_eq!(fallback.protocol_ir, declared.protocol_ir);
        let mut without_follow = declared.program_timing.clone().unwrap();
        without_follow.replies.as_mut().unwrap().follow = None;
        assert_eq!(fallback.program_timing, Some(without_follow));
        let timing = suppressed.program_timing.unwrap();
        assert_eq!((timing.completed, timing.replies.unwrap().consumed), (0, 1));
        assert_eq!(declared.program_flows, suppressed.program_flows);
        assert_eq!(declared.attach_plan, suppressed.attach_plan);
        assert_eq!(declared.fragment_params, suppressed.fragment_params);
        assert!(suppressed.protocol_ir.is_empty());
    }
}

fn timed_replies(
    source: &str,
    facts: impl IntoIterator<Item = FactEnvelope>,
    end_ms: u64,
) -> gewyvern::export::ExportBundle {
    use gewyvern::dsl::compile_str;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    use std::time::{Duration, UNIX_EPOCH};

    let binding = compile_str(source).unwrap();
    let mut session = RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
    for fact in facts {
        session.ingest(fact);
    }
    session.freeze(UNIX_EPOCH + Duration::from_millis(end_ms));
    session.into_export_bundle()
}

#[test]
fn radius_follow_joins_interleaved_rounds_without_changing_single_round_evidence() {
    use gewyvern::export::ExportBundle;
    let src = include_str!("../../protocols/radius/access/main.gewy");
    let facts = [
        r(1, Egress, 1, 40),
        r(2, Egress, 1, 41),
        marked(3, 11, 41, &[9]),
        marked(4, 11, 40, &[0, 9]),
        marked(5, 1, 42, &[9]),
        marked(6, 1, 43, &[0, 9]),
        marked(7, 11, 43, &[7]),
        r(8, Ingress, 3, 42),
        marked(9, 1, 44, &[7]),
        r(10, Ingress, 2, 44),
        r(11, Ingress, 2, 44),
    ];
    let plain = src
        .lines()
        .filter(|s| !s.contains("|> follow "))
        .collect::<Vec<_>>()
        .join("\n");
    let unlinked = timed_replies(&plain, facts.clone(), 200);
    let bundle = timed_replies(src, facts, 200);
    assert_eq!(bundle.protocol_ir, unlinked.protocol_ir);
    assert_eq!(bundle.program_flows, unlinked.program_flows);
    let mut timing = bundle.program_timing.clone().unwrap();
    assert!(timing.valid());
    let follow = timing.replies.as_mut().unwrap().follow.take().unwrap();
    assert_eq!(Some(timing), unlinked.program_timing);
    assert_eq!(
        (follow.linked, follow.max_rounds, follow.ambiguous),
        (3, 3, 0)
    );
    assert_eq!(follow.outcomes.len(), 3);
    let chains = follow.chains.unwrap();
    assert_eq!((chains.completed, chains.open, chains.partial), (2, 0, 0));
    let gaps = chains.wait.unwrap();
    assert_eq!((gaps.samples, gaps.p50_ns), (3, 20_000_000));
    assert_eq!(chains.terminals.len(), 2);
    for (name, total, wait) in [("access_accept", 90, 40), ("access_reject", 60, 20)] {
        let terminal = &chains.terminals[name];
        assert_eq!(terminal.observed, 1);
        assert_eq!(terminal.total.as_ref().unwrap().p99_ns, total * 1_000_000);
        assert_eq!(
            terminal.wait_total.as_ref().unwrap().p99_ns,
            wait * 1_000_000
        );
    }
    for name in ["access_accept", "access_challenge", "access_reject"] {
        assert_eq!(follow.outcomes[name], 1);
    }
    let json = bundle.to_json();
    let replay = ExportBundle::from_json(&json).unwrap().replay().unwrap();
    assert_eq!(replay.program_timing, bundle.program_timing);
    let mut old: serde_json::Value = serde_json::from_str(&json).unwrap();
    old["program_timing"]["replies"]["follow"]
        .as_object_mut()
        .unwrap()
        .remove("chains");
    let old = ExportBundle::from_json(&old.to_string())
        .unwrap()
        .replay()
        .unwrap();
    assert!(
        old.program_timing
            .unwrap()
            .replies
            .unwrap()
            .follow
            .unwrap()
            .chains
            .is_none()
    );
    let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
    // Three links but only one intermediate Challenge: four rounds are impossible.
    bad["program_timing"]["replies"]["follow"]["max_rounds"] = 4.into();
    assert!(ExportBundle::from_json(&bad.to_string()).is_err());
    for path in [
        "/linked",
        "/max_rounds",
        "/outcomes/access_accept",
        "/ambiguous",
        "/chains/completed",
        "/chains/open",
        "/chains/partial",
        "/chains/wait/samples",
        "/chains/terminals/access_accept/observed",
        "/chains/terminals/access_accept/total/samples",
        "/chains/terminals/access_reject/wait_total/samples",
    ] {
        let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
        *bad["program_timing"]["replies"]["follow"]
            .pointer_mut(path)
            .unwrap() = 99.into();
        assert!(ExportBundle::from_json(&bad.to_string()).is_err(), "{path}");
    }
}

#[test]
fn radius_chain_policy_tracks_the_first_deadline_crossing_without_dropping_late_results() {
    use gewylang_ir::ChainWait::{AwaitReply, AwaitRequest};
    use gewyvern::export::ExportBundle;
    let src = include_str!("../../protocols/radius/access/main.gewy");
    let facts = [
        r(1, Egress, 1, 7),
        marked(2, 11, 7, &[3]),
        marked(4, 1, 8, &[3]),
        marked(5, 11, 8, &[4]),
        marked(8, 1, 9, &[4]),
        r(11, Ingress, 3, 9),
    ];
    let run = |n: usize, end, limits: &str| {
        let program = src.replace(", timeout_ms: 3000, max_rounds: 4", limits);
        timed_replies(&program, facts[..n].iter().cloned(), end)
    };
    for (n, end, ms, expected) in [
        (4, 70, 60, None), // exactly on deadline
        (4, 71, 60, Some((3, AwaitRequest))),
        (5, 90, 60, Some((3, AwaitRequest))), // request arrived after the breach
        (5, 90, 75, Some((3, AwaitReply))),
        (6, 120, 75, Some((3, AwaitReply))),
        (6, 120, 60, Some((3, AwaitRequest))),
        (6, 120, 30, Some((2, AwaitReply))),
        (6, 120, 10, Some((2, AwaitRequest))),
        (6, 120, 5, Some((1, AwaitReply))),
        (6, 120, 100, None),
    ] {
        let bundle = run(n, end, &format!(", timeout_ms: {ms}, max_rounds: 2"));
        let t = bundle.program_timing.unwrap();
        assert!(t.valid() && !t.truncated);
        assert_eq!((t.late, t.timed_out), (0, 0));
        let c = t.replies.unwrap().follow.unwrap().chains.unwrap();
        let p = c.policy.unwrap();
        assert_eq!(p.over_limit, usize::from(n > 4));
        assert_eq!(p.pending, usize::from(n < 6 && expected.is_none()));
        assert_eq!(p.timed_out, usize::from(n < 6 && expected.is_some()));
        assert_eq!(p.late, usize::from(n == 6 && expected.is_some()));
        assert_eq!(p.attributions.first().map(|a| (a.round, a.phase)), expected);
        if n == 6 {
            assert_eq!(c.completed, 1);
            assert_eq!(
                c.terminals["access_reject"].total.as_ref().unwrap().p50_ns,
                100_000_000
            );
        }
    }
    let plain = run(6, 120, "");
    // The third request crossed the cap even though the next marker is absent.
    let mut untrackable = facts.clone();
    untrackable[5] = r(11, Ingress, 11, 9);
    let extra = timed_replies(
        &src.replace("max_rounds: 4", "max_rounds: 2"),
        untrackable,
        120,
    );
    let t = extra.program_timing.unwrap();
    assert!(t.valid());
    let c = t.replies.unwrap().follow.unwrap().chains.unwrap();
    assert_eq!(
        (c.completed, c.open, c.policy.unwrap().over_limit),
        (0, 1, 1)
    );
    let limited = run(6, 120, ", max_rounds: 2");
    assert_eq!(plain.protocol_ir, limited.protocol_ir);
    let mut timing = limited.program_timing.clone().unwrap();
    let policy = timing
        .replies
        .as_mut()
        .unwrap()
        .follow
        .as_mut()
        .unwrap()
        .chains
        .as_mut()
        .unwrap()
        .policy
        .take()
        .unwrap();
    assert_eq!((policy.over_limit, policy.late), (1, 0));
    assert_eq!(Some(timing), plain.program_timing);

    let late = run(6, 120, ", timeout_ms: 75, max_rounds: 2");
    let json = late.to_json();
    assert_eq!(
        ExportBundle::from_json(&json)
            .unwrap()
            .replay()
            .unwrap()
            .program_timing,
        late.program_timing
    );
    for (path, value) in [
        ("/timeout_ms", 5001),
        ("/timeout_ms", 100),
        ("/max_rounds", 1),
        ("/max_rounds", 3),
        ("/over_limit", 0),
        ("/late", 0),
        ("/over_limit", 2),
        ("/attributions/0/round", 4),
        ("/attributions/0/late", 0),
    ] {
        let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
        *bad["program_timing"]["replies"]["follow"]["chains"]["policy"]
            .pointer_mut(path)
            .unwrap() = value.into();
        assert!(ExportBundle::from_json(&bad.to_string()).is_err(), "{path}");
    }
}

#[test]
fn radius_chain_assertions_distinguish_failed_paths_from_missing_evidence() {
    use gewylang_ir::AssertionVerdict::{Fail, Pass, Unknown};
    use gewyvern::export::ExportBundle;
    let src = include_str!("../../docs/examples/radius-chain-assertions.gewy").replace(
        "90, wait_ms: 20, gap_ms: 10",
        "100, wait_ms: 50, gap_ms: 30",
    );
    let facts = [
        r(1, Egress, 1, 7),
        marked(2, 11, 7, &[3]),
        marked(4, 1, 8, &[3]),
        marked(5, 11, 8, &[4]),
        marked(8, 1, 9, &[4]),
        r(11, Ingress, 2, 9),
    ];
    let checks = |bundle: &ExportBundle| {
        let t = bundle.program_timing.as_ref().unwrap();
        assert!(t.valid(), "{t:?}");
        t.replies
            .as_ref()
            .unwrap()
            .follow
            .as_ref()
            .unwrap()
            .chains
            .as_ref()
            .unwrap()
            .assertions
            .clone()
            .unwrap()
    };
    let run = |program: &str, events: &[FactEnvelope]| {
        timed_replies(program, events.iter().cloned(), 200)
    };
    let full = run(&src, &facts);
    let a = checks(&full);
    assert_eq!((a.verdict, a.passed, a.failed), (Pass, 1, 0));
    assert_eq!(
        (a.expected_paths[0].matched, a.expected_paths[1].matched),
        (0, 1)
    );
    let plain = src
        .lines()
        .filter(|line| !line.contains("|> assert "))
        .collect::<Vec<_>>()
        .join("\n");
    let without = run(&plain, &facts);
    assert_eq!(full.protocol_ir, without.protocol_ir);
    assert_eq!(full.program_flows, without.program_flows);
    let mut timing = full.program_timing.clone().unwrap();
    timing
        .replies
        .as_mut()
        .unwrap()
        .follow
        .as_mut()
        .unwrap()
        .chains
        .as_mut()
        .unwrap()
        .assertions = None;
    assert_eq!(Some(timing), without.program_timing);
    for events in [&facts[..2], &facts[..4], &facts[..5], &facts[2..]] {
        let a = checks(&run(&src, events));
        assert_eq!((a.verdict, a.passed, a.failed), (Unknown, 0, 0));
    }
    let mut mixed = facts.to_vec();
    mixed.extend([r(12, Egress, 1, 10), marked(13, 11, 10, &[5])]);
    let a = checks(&run(&src, &mixed));
    assert_eq!((a.verdict, a.passed, a.failed), (Unknown, 1, 0));
    let strict = src.replace("gap_ms: 30", "gap_ms: 29");
    let a = checks(&run(&strict, &mixed));
    assert_eq!((a.verdict, a.failed, a.gap.unwrap().exceeded), (Fail, 1, 1));
    assert_eq!(
        (a.total.unwrap().exceeded, a.wait.unwrap().exceeded),
        (0, 0)
    );
    mixed.extend([marked(14, 1, 11, &[5]), r(15, Ingress, 3, 11)]);
    let a = checks(&run(&src, &mixed));
    assert_eq!(
        (a.verdict, a.passed, a.expected_paths[0].matched),
        (Pass, 2, 1)
    );
    mixed[9] = r(15, Ingress, 2, 11);
    let a = checks(&run(&src, &mixed));
    assert_eq!(
        (
            a.verdict,
            a.passed,
            a.failed,
            a.unexpected_terminal,
            a.unexpected_path
        ),
        (Fail, 1, 1, 0, 1)
    );
    let reject = src
        .replace(
            ":terminal, :access_accept, :access_reject",
            ":terminal, :access_reject",
        )
        .replace(
            ":access_challenge, :access_challenge, :access_accept",
            ":access_challenge, :access_challenge, :access_reject",
        );
    let a = checks(&run(&reject, &facts));
    assert_eq!(
        (
            a.verdict,
            a.failed,
            a.unexpected_terminal,
            a.unexpected_path
        ),
        (Fail, 1, 1, 1)
    );

    let json = full.to_json();
    assert_eq!(
        ExportBundle::from_json(&json)
            .unwrap()
            .replay()
            .unwrap()
            .program_timing,
        full.program_timing
    );
    for (path, value) in [
        ("/verdict", "fail".into()),
        ("/passed", 2.into()),
        ("/unexpected_terminal", 1.into()),
        ("/expected_paths/1/matched", 0.into()),
        ("/expected_paths/1/rounds", 2.into()),
        ("/allowed_terminals/1", "access_challenge".into()),
        ("/total/limit_ms", 99.into()),
        ("/wait/limit_ms", 49.into()),
        ("/gap/limit_ms", 29.into()),
        ("/gap/limit_ms", 5001.into()),
        ("/total/exceeded", 1.into()),
        ("/unexpected_path", 1.into()),
    ] {
        let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
        *bad["program_timing"]["replies"]["follow"]["chains"]["assertions"]
            .pointer_mut(path)
            .unwrap() = value;
        assert!(ExportBundle::from_json(&bad.to_string()).is_err(), "{path}");
    }
}

#[test]
fn radius_chain_does_not_promote_a_continuation_or_an_orphan_suffix() {
    let src = include_str!("../../protocols/radius/access/main.gewy");
    let check = |facts, expected| {
        let t = timed_replies(src, facts, 300).program_timing.unwrap();
        assert!(t.valid() && !t.truncated);
        let f = t.replies.unwrap().follow.unwrap();
        let c = f.chains.unwrap();
        assert_eq!((c.completed, c.open, c.partial), expected);
        let p = c.policy.unwrap();
        assert_eq!(
            (p.pending, p.timed_out, p.late, p.over_limit),
            (c.open, 0, 0, 0)
        );
        assert!(c.terminals.is_empty());
        assert_eq!(c.wait.unwrap().samples, 1);
    };
    let mut prefix = vec![
        r(1, Egress, 1, 7),
        marked(2, 11, 7, &[3]),
        marked(3, 1, 8, &[3]),
        marked(4, 11, 8, &[4]),
        marked(5, 1, 9, &[4]),
    ];
    check(prefix.clone(), (0, 1, 0));
    prefix.push(r(6, Ingress, 2, 9));
    check(prefix[2..].to_vec(), (0, 0, 1));
    let mut duplicated = prefix[2..].to_vec();
    duplicated[0] = duplicate_marker(3, 1, 8);
    check(duplicated, (0, 0, 1));
    // A second claimant invalidates only the first edge, not the measured suffix gap.
    prefix.push(marked(7, 1, 10, &[3]));
    check(prefix, (0, 0, 1));
}

fn marked(id: u64, code: u8, identifier: u8, tags: &[u8]) -> FactEnvelope {
    let mut bytes = radius(code, identifier);
    if !tags.is_empty() {
        bytes.extend([24, 2 + tags.len() as u8]);
        bytes.extend(tags);
    }
    bytes[3] = bytes.len() as u8;
    datagram(
        id,
        42,
        if code == 1 { Egress } else { Ingress },
        (53000, 1812),
        &bytes,
    )
}

fn duplicate_marker(id: u64, code: u8, identifier: u8) -> FactEnvelope {
    let mut bytes = radius(code, identifier);
    bytes[3] = 26;
    bytes.extend([24, 3, 3, 24, 3, 3]);
    datagram(
        id,
        42,
        if code == 1 { Egress } else { Ingress },
        (53000, 1812),
        &bytes,
    )
}

#[test]
fn radius_follow_rejects_competing_missing_duplicate_or_unscoped_evidence() {
    let src = include_str!("../../protocols/radius/access/main.gewy");
    let test = |facts: Vec<FactEnvelope>, linked, ambiguous| {
        let t = timed_replies(src, facts, 200).program_timing.unwrap();
        assert!(t.valid() && !t.truncated);
        let follow = t.replies.unwrap().follow.unwrap();
        assert_eq!((follow.linked, follow.ambiguous), (linked, ambiguous));
    };
    let initial = r(1, Egress, 1, 7);
    let challenge = marked(2, 11, 7, &[3]);
    let next = marked(3, 1, 8, &[3]);
    let answer = r(4, Ingress, 2, 8);
    for (parent, child) in [
        (challenge.clone(), marked(3, 1, 8, &[])),
        (challenge.clone(), marked(3, 1, 8, &[4])),
        (challenge.clone(), duplicate_marker(3, 1, 8)),
        (duplicate_marker(2, 11, 7), next.clone()),
        (marked(2, 11, 9, &[3]), next.clone()),
    ] {
        test(vec![initial.clone(), parent, child, answer.clone()], 0, 0);
    }
    test(
        vec![
            initial.clone(),
            challenge.clone(),
            edit(next.clone(), |p| p.local_port = Some(53001)),
            edit(answer.clone(), |p| p.local_port = Some(53001)),
        ],
        0,
        0,
    );
    let matched = vec![initial, challenge, next, answer];
    test(matched.clone(), 1, 0);
    for later in [
        [marked(5, 1, 9, &[3]), r(6, Ingress, 3, 9)],
        [r(5, Egress, 1, 9), marked(6, 11, 9, &[3])],
    ] {
        let mut facts = matched.clone();
        facts.extend(later);
        test(facts, 0, 1);
    }
}

#[test]
fn radius_reply_groups_continue_after_success_and_do_not_invent_outcomes_for_timeouts() {
    use gewyvern::export::ExportBundle;
    let source = include_str!("../../protocols/radius/access/main.gewy")
        .replace(
            ":access_accept, :complete",
            ":access_accept, :complete, timeout_ms: 10",
        )
        .replace(
            ":access_reject, :consume",
            ":access_reject, :consume, timeout_ms: 10",
        );
    let bundle = timed_replies(
        &source,
        [
            r(1, Egress, 1, 7),
            r(2, Ingress, 2, 7),
            r(3, Egress, 1, 8),
            r(4, Egress, 1, 7),
            r(5, Ingress, 3, 8),
            r(6, Ingress, 11, 7),
            r(7, Ingress, 2, 7), // Challenge has already retired this request.
            r(8, Egress, 1, 7),
            r(11, Ingress, 2, 7),
            r(12, Egress, 1, 9),
            r(13, Egress, 1, 9),
            r(14, Ingress, 2, 9),
            r(15, Egress, 1, 10),
            r(16, Egress, 1, 11),
        ],
        1160,
    );
    assert_eq!(bundle.protocol_ir.len(), 1);
    let t = bundle.program_timing.as_ref().unwrap();
    assert!(t.valid() && !t.truncated && t.total.is_none() && t.transitions.is_empty());
    assert_eq!((t.completed, t.late, t.ambiguous), (2, 1, 1));
    assert_eq!((t.timed_out, t.pending), (1, 1));
    let replies = t.replies.as_ref().unwrap();
    assert_eq!((replies.consumed, replies.consumed_late), (2, 1));
    let wait = &replies.waits["access_request"];
    assert_eq!((wait.timed_out, wait.pending), (1, 1));
    let rows = &replies.terminals;
    assert_eq!(rows.len(), 3);
    let accept = rows[0].total.as_ref().unwrap();
    assert_eq!(
        (accept.samples, accept.p50_ns, accept.p95_ns, accept.p99_ns),
        (2, 10_000_000, 30_000_000, 30_000_000)
    );
    for (row, name, late) in [
        (&rows[1], "access_challenge", 0),
        (&rows[2], "access_reject", 1),
    ] {
        assert_eq!(
            (
                row.reply.as_str(),
                row.action.as_str(),
                row.observed,
                row.late
            ),
            (name, "consume", 1, late)
        );
        assert_eq!(row.total.as_ref().unwrap().p50_ns, 20_000_000);
    }
    let json = bundle.to_json();
    let replay = ExportBundle::from_json(&json).unwrap().replay().unwrap();
    assert_eq!(replay.program_timing, bundle.program_timing);
    for path in [
        "/consumed",
        "/terminals/0/total/samples",
        "/waits/access_request/timed_out",
    ] {
        let mut bad: serde_json::Value = serde_json::from_str(&json).unwrap();
        *bad["program_timing"]["replies"].pointer_mut(path).unwrap() = 99.into();
        assert!(ExportBundle::from_json(&bad.to_string()).is_err(), "{path}");
    }
}

#[test]
fn kerberos_shared_error_keeps_independent_as_and_tgs_clocks() {
    let bundle = timed_replies(
        include_str!("../../protocols/kerberos/as-error/main.gewy"),
        [
            k(1, Egress, 0x6c),
            k(2, Ingress, 0x7e),
            k(3, Egress, 0x6a),
            k(4, Ingress, 0x6d),
            k(5, Ingress, 0x7e),
        ],
        100,
    );
    let timing = bundle.program_timing.unwrap();
    assert!(timing.valid() && !timing.truncated);
    assert_eq!((timing.completed, timing.pending), (1, 0));
    let replies = timing.replies.unwrap();
    assert_eq!(replies.consumed, 1);
    let rows = replies
        .terminals
        .iter()
        .filter(|t| t.observed > 0)
        .map(|t| {
            (
                t.request.as_str(),
                t.reply.as_str(),
                t.action.as_str(),
                t.total.as_ref().unwrap().p50_ns,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            ("as_request", "error", "complete", 20_000_000),
            ("tgs_request", "error", "consume", 10_000_000),
        ]
    );
}

#[test]
fn consumed_challenge_does_not_qualify_a_late_accept_or_block_a_fresh_request() {
    let access = Entry::new("radius", "access", 1812);
    let sent = "send_access_request";
    let received = "receive_access_accept";
    check(
        &access,
        &[
            r(3, Egress, 1, 7),
            r(4, Ingress, 11, 7),
            r(5, Ingress, 2, 7),
            r(6, Egress, 1, 7),
            r(7, Ingress, 2, 7),
        ],
        &[sent, received, sent, received],
        Some("radius_access"),
    );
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
