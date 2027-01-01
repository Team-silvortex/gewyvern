use gewyvern::evidence::dns::{
    Assessment, ClientContext, GapReason, InputError, diagnose, diagnose_with_client_completed,
    diagnose_with_status,
};
use gewyvern::ledger::{FactEnvelope, FactId, FactKind, PacketDir, SessionId, UdpOffloadSegment};
use gewyvern::live_capture::{CaptureOptions, CaptureSnapshot, session_config};
use gewyvern::packet_capture::{CapturedUdpDatagram, PacketObservation};
use gewyvern::runtime::RuntimeSession;
use serde_json::{Value, json};
use std::time::{Duration, UNIX_EPOCH};

const UDP: &str = include_str!("../../docs/fixtures/dns-evidence-udp-synthetic.json");
const TCP: &str = include_str!("../../docs/fixtures/dns-evidence-tcp-synthetic.json");

fn message(id: u16, flags: u16) -> Vec<u8> {
    let mut bytes = [id, flags, 1, 0, 0, 0]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    bytes.extend(b"\x05large\x08fallback\x04test\0\0\x10\0\x01");
    bytes
}

fn packet(id: u64, ts_ms: u64, response: bool, bytes: &[u8]) -> FactEnvelope {
    let local = "192.0.2.1:43210".parse().unwrap();
    let remote = "192.0.2.2:53".parse().unwrap();
    CapturedUdpDatagram {
        source: if response { remote } else { local },
        destination: if response { local } else { remote },
        ip_header_len: 20,
        total_len: bytes.len() as u32 + 28,
        payload_len: bytes.len() as u16,
        payload_prefix: &bytes[..bytes.len().min(128)],
    }
    .into_fact(PacketObservation {
        id: FactId(id),
        session: SessionId(1),
        ts: UNIX_EPOCH + Duration::from_millis(ts_ms),
        cpu: 0,
        ifindex: 1,
        netns: 1,
        socket_cookie: 1234567891,
        direction: if response {
            PacketDir::Ingress
        } else {
            PacketDir::Egress
        },
    })
    .unwrap()
}

fn export(facts: Vec<FactEnvelope>) -> String {
    let fixture: Value = serde_json::from_str(UDP).unwrap();
    let mut capture: CaptureSnapshot = serde_json::from_value(fixture["capture"].clone()).unwrap();
    let mut session = RuntimeSession::start(
        session_config(
            super::packet_only_entry("udp"),
            &CaptureOptions {
                cgroup: capture.cgroup.clone().into(),
                udp_port: 53,
                ring_bytes: 4096,
                max_facts: 4096,
            },
        )
        .unwrap(),
    )
    .unwrap();
    capture.kernel.matched = facts.len() as u64;
    capture.received = capture.kernel.matched;
    capture.retained = capture.received;
    for fact in facts {
        session.ingest(fact);
    }
    let mut bundle = session.into_export_bundle();
    bundle.capture = Some(capture);
    bundle.ingest_trust_mode = "unverified-local".into();
    bundle.to_json()
}

fn udp(value: &Value) -> gewyvern::evidence::dns::Udp {
    diagnose(Some(&value.to_string()), None)
        .unwrap()
        .udp
        .unwrap()
}

#[test]
fn synthetic_walkthrough_uses_real_export_fields_and_separates_transports() {
    let full = export(vec![
        packet(1, 1000, false, &message(29713, 0x0100)),
        packet(2, 1023, true, &message(29713, 0x8380)),
    ]);
    let raw = serde_json::from_str::<Value>(&full).unwrap();
    let projection = serde_json::from_str::<Value>(UDP).unwrap();
    assert_eq!(
        raw["debug_summary"]["degraded"],
        projection["debug_summary"]["degraded"]
    );
    for key in ["capture", "facts", "rejected_facts", "ingest_trust_mode"] {
        assert_eq!(raw[key], projection[key]);
    }
    let report = diagnose(Some(&full), Some(TCP)).unwrap();
    assert_eq!(report.assessment, Assessment::Observed);
    assert_eq!(report.tcp_retry, "not_established");
    let v = serde_json::to_value(report).unwrap();
    assert_eq!(
        v,
        serde_json::to_value(diagnose(Some(UDP), Some(TCP)).unwrap()).unwrap()
    );
    assert_eq!(v["udp"]["matched_pairs"], 1);
    assert_eq!(v["udp"]["messages"]["truncated_responses"], 1);
    assert_eq!(v["udp"]["noerror_zero_answers"], 0);
    assert_eq!(v["udp"]["examples"][0]["elapsed_ms"], 23);
    assert_eq!(v["tcp"]["candidate_pairs"], 2);
    let rows = v["tcp"]["examples"].as_array().unwrap();
    for (i, q, r, rcode) in [(12802, 1, 0, 3), (29713, 0, 1, 0)] {
        let pair = rows.iter().find(|row| row["message_id"] == i).unwrap();
        assert_eq!(pair["query_index"], q);
        assert_eq!(pair["response_index"], r);
        assert_eq!(pair["header_rcode"], rcode);
    }
    for private in [
        "fallback",
        "synthetic-private-scope",
        "/sys/",
        "payload_bytes",
        "payload_byte",
        "payload_prefix",
        "socket_cookie",
        "1234567891",
        "987654321",
        "sk_cookie",
    ] {
        assert!(!v.to_string().contains(private), "leaked {private}");
    }
}

#[test]
fn reordered_example_agrees_with_the_saved_client_summary_not_just_reply_order() {
    let oracle: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_dns_reuse_linux_x86_64_20261207.json"
    ))
    .unwrap();
    let case = &oracle["cases"]["reuse-reverse"];
    let t = diagnose(None, Some(TCP)).unwrap().tcp.unwrap();
    assert_eq!(
        t.candidate_pairs,
        case["queries_id_length"].as_array().unwrap().len()
    );
    assert_eq!(t.examples.len(), t.candidate_pairs);
    for pair in &t.examples {
        let id = pair.dns.message_id;
        assert_eq!(
            case["queries_id_length"][pair.query_index],
            json!([id, pair.query_bytes])
        );
        assert_eq!(
            case["complete_client_responses_id_length_rcode"][pair.response_index],
            json!([id, pair.response_bytes, pair.dns.header_rcode])
        );
        assert_eq!(case["observer_response_ids"][pair.response_index], id);
    }
    // A summary is an independent reference, not an alternate capture format.
    assert_eq!(
        diagnose(None, Some(&oracle.to_string())).unwrap_err(),
        InputError::InvalidTcp
    );
}

#[test]
fn only_matching_questions_in_one_socket_scope_qualify() {
    let q = message(42, 0x100);
    let mut r = message(42, 0x8183);
    r[13] = b'L';
    let full = export(vec![packet(1, 10, false, &q), packet(2, 11, true, &r)]);
    let report = diagnose(Some(&full), None).unwrap();
    let u = report.udp.unwrap();
    assert_eq!(u.matched_pairs, 1);
    assert_eq!(u.messages.header_rcode_counts[&3], 1);
    assert_eq!(u.noerror_zero_answers, 0);
    for i in [14, 35, 36] {
        let mut different = r.clone();
        different[i] ^= 1;
        let full = export(vec![
            packet(1, 10, false, &q),
            packet(2, 11, true, &different),
        ]);
        let u = diagnose(Some(&full), None).unwrap().udp.unwrap();
        assert_eq!((u.matched_pairs, u.gaps.question_mismatch), (0, 1));
    }
    for (field, value) in [
        ("session", 2),
        ("netns", 2),
        ("sk_cookie", 42),
        ("local_port", 10000),
    ] {
        let mut v: Value = serde_json::from_str(&full).unwrap();
        if field == "session" {
            v["facts"][1][field] = json!(value);
        } else {
            v["facts"][1]["kind"][field] = json!(value);
        }
        let u = udp(&v);
        assert_eq!(
            (u.matched_pairs, u.gaps.query_only, u.gaps.response_only),
            (0, 1, 1)
        );
        assert!(u.elapsed_ms.is_none());
    }
}

#[test]
fn repeated_observations_retire_the_candidate_without_inventing_client_outcomes() {
    // The response is apparently paired until a repeat on either side
    // invalidates that entire scoped ID. The other ID remains independent.
    for first_is_reply in [false, true] {
        let events = [
            (9, false),
            (9, true),
            (9, first_is_reply),
            (9, !first_is_reply),
            (9, first_is_reply),
            (10, false),
            (10, true),
            (11, false),
        ];
        for end in 1..=events.len() {
            let raw = export(
                events[..end]
                    .iter()
                    .enumerate()
                    .map(|(i, &(id, reply))| {
                        packet(
                            i as u64 + 1,
                            100 + i as u64,
                            reply,
                            &message(id, if reply { 0x8183 } else { 0x0100 }),
                        )
                    })
                    .collect(),
            );
            let count = u64::from(end == 2 || end >= 7);
            let r = diagnose_with_client_completed(&raw, count).unwrap();
            assert_eq!(r.completion_check.unwrap().absolute_difference, 0);
            assert!(r.client_context.is_none());
            assert_eq!(r.tcp_retry, "not_established");
            assert_eq!(
                r.assessment,
                if end == 2 {
                    Assessment::Observed
                } else {
                    Assessment::Gaps
                }
            );
            let u = r.udp.unwrap();
            assert!(!u.capture.incomplete);
            assert_eq!(u.gaps.ambiguous_id, usize::from(end >= 3));
            if end >= 4 {
                let gap = &u.gap_examples[0];
                assert_eq!(
                    gap.repeated_query.as_deref(),
                    Some(if first_is_reply { "4" } else { "3" })
                );
                assert_eq!(
                    gap.repeated_response.as_deref(),
                    Some(if first_is_reply { "3" } else { "4" })
                );
            }
        }
    }
}

#[test]
fn a_full_gap_preview_keeps_later_repeats_and_orphans_without_promoting_them() {
    let mut facts = (1..=40)
        .map(|id| packet(id, id, false, &message(id as u16, 0x0100)))
        .collect::<Vec<_>>();
    for (n, (id, reply)) in [
        (41, false),
        (41, false),
        (42, true),
        (42, true),
        (43, true),
        (44, false),
        (44, true),
    ]
    .into_iter()
    .enumerate()
    {
        facts.push(packet(
            41 + n as u64,
            41 + n as u64,
            reply,
            &message(id, if reply { 0x8180 } else { 0x0100 }),
        ));
    }
    let raw = export(facts);
    let r = diagnose_with_client_completed(&raw, 1).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.completion_check.unwrap().absolute_difference, 0);
    let u = r.udp.unwrap();
    assert_eq!(
        (u.gaps.query_only, u.gaps.ambiguous_id, u.gaps.response_only),
        (40, 2, 1)
    );
    assert_eq!(u.gap_examples.len(), 32);
    assert!(
        u.gap_examples
            .iter()
            .any(|g| g.repeated_query.as_deref() == Some("42"))
    );
    assert!(
        u.gap_examples
            .iter()
            .any(|g| g.repeated_response.as_deref() == Some("44"))
    );
    assert!(
        u.gap_examples
            .iter()
            .any(|g| g.reason == GapReason::ResponseOnly)
    );
    assert_eq!(u.examples[0].dns.message_id, 44);
}

#[test]
fn correcting_a_udp_count_restores_only_the_original_evidence_assessment() {
    let restart = include_str!("../../docs/fixtures/dns-evidence-status-restart-synthetic.json");
    let partial = include_str!("../../docs/fixtures/dns-evidence-repeats-synthetic.json");
    let mut empty: Value = serde_json::from_str(UDP).unwrap();
    empty["facts"] = json!([]);
    empty["debug_summary"]["accepted_facts"] = json!(0);
    let empty = empty.to_string();
    for (udp, status, observed, verdict) in [
        (UDP, Some(restart), 1, Assessment::Gaps),
        (partial, None, 1, Assessment::Gaps),
        (UDP, None, 1, Assessment::Observed),
        (empty.as_str(), None, 0, Assessment::NoObservations),
    ] {
        let read = || diagnose_with_status(Some(udp), None, status).unwrap();
        let mut report = read();
        assert_eq!(report.assessment, verdict);
        for n in [
            u64::MAX,
            observed + 1,
            observed,
            observed,
            observed + 1,
            observed,
        ] {
            report = report
                .with_udp_client_counts(Some(n), ClientContext::default())
                .unwrap();
            let fresh = read()
                .with_udp_client_counts(Some(n), ClientContext::default())
                .unwrap();
            assert_eq!(report.assessment, fresh.assessment, "count={n}");
            assert_eq!(json!(&report), json!(fresh));
        }
    }
}

#[test]
fn supplementing_client_context_keeps_the_other_count_and_explicit_zero() {
    let mut report = diagnose_with_client_completed(UDP, 1).unwrap();
    for (retries, timeouts) in [(None, Some(2)), (Some(3), None), (None, Some(0))] {
        report = report
            .with_udp_client_counts(
                None,
                ClientContext {
                    client_retransmissions: retries,
                    client_timeouts: timeouts,
                },
            )
            .unwrap();
    }
    assert_eq!(report.assessment, Assessment::Observed);
    assert_eq!(report.completion_check.unwrap().client_completed, 1);
    assert_eq!(
        json!(report.client_context),
        json!({
            "client_retransmissions":3, "client_timeouts":0
        })
    );
}

#[test]
fn context_cannot_fill_an_empty_window_or_assign_udp_completions_to_tcp() {
    let mut empty: Value = serde_json::from_str(UDP).unwrap();
    empty["facts"] = json!([]);
    empty["debug_summary"]["accepted_facts"] = json!(0);
    let reported = || ClientContext {
        client_retransmissions: Some(2),
        client_timeouts: Some(1),
    };
    let r = diagnose(Some(&empty.to_string()), None)
        .unwrap()
        .with_udp_client_counts(Some(0), reported())
        .unwrap();
    assert_eq!(r.assessment, Assessment::NoObservations);
    assert_eq!(r.client_context, Some(reported()));
    assert_eq!(r.completion_check.unwrap().absolute_difference, 0);
    for completed in [None, Some(2)] {
        assert_eq!(
            diagnose(None, Some(TCP))
                .unwrap()
                .with_udp_client_counts(completed, reported())
                .unwrap_err(),
            InputError::UdpRequired
        );
    }
}

#[test]
fn late_duplicate_or_reused_id_does_not_create_a_second_timing() {
    for duplicate_query in [true, false] {
        let mut facts = vec![
            packet(1, 100, false, &message(9, 0x0100)),
            packet(2, 110, true, &message(9, 0x8180)),
        ];
        let flags = if duplicate_query { 0x0100 } else { 0x8180 };
        facts.push(packet(3, 120, !duplicate_query, &message(9, flags)));
        let report = diagnose(Some(&export(facts)), None).unwrap();
        assert_eq!(report.assessment, Assessment::Gaps);
        let u = report.udp.unwrap();
        assert_eq!((u.matched_pairs, u.gaps.ambiguous_id), (0, 1));
        assert!(u.elapsed_ms.is_none());
        let gap = &u.gap_examples[0];
        assert_eq!(gap.reason, GapReason::AmbiguousId);
        assert_eq!(
            (gap.query.as_deref(), gap.response.as_deref()),
            (Some("1"), Some("2"))
        );
        assert_eq!(
            gap.repeated_query.as_deref(),
            duplicate_query.then_some("3")
        );
        assert_eq!(
            gap.repeated_response.as_deref(),
            (!duplicate_query).then_some("3")
        );
    }
    let mut v: Value = serde_json::from_str(UDP).unwrap();
    v["facts"][1]["ts_ms"] = json!(990);
    assert_eq!(udp(&v).reversed_pairs, 1);
    v["facts"][1]["ts_ms"] = json!(1000);
    assert_eq!(udp(&v).elapsed_ms.unwrap().p99, 0);
}

#[test]
fn truncated_prefix_compression_and_wrong_direction_are_not_complete_questions() {
    let q = message(7, 0x0100);
    let mut r = message(7, 0x8380);
    let mut cases = vec![
        vec![],
        r[..1].to_vec(),
        r[..11].to_vec(),
        r[..12].to_vec(),
        r[..r.len() - 1].to_vec(),
        q.clone(),
    ];
    r[12] = 0xc0;
    cases.push(r);
    let mut long = q[..12].to_vec();
    long[2] = 0x81;
    for _ in 0..2 {
        long.push(60);
        long.extend([b'a'; 60]);
    }
    long.extend([0, 0, 1, 0, 1]);
    cases.push(long);
    for incomplete in cases {
        let text = export(vec![
            packet(1, 1, false, &q),
            packet(2, 2, true, &incomplete),
        ]);
        let report = diagnose(Some(&text), None).unwrap();
        assert_eq!(report.assessment, Assessment::Gaps);
        let u = report.udp.unwrap();
        assert_eq!((u.matched_pairs, u.unsupported_messages), (0, 1));
        assert_eq!(u.unsupported_fact_ids, ["2"]);
    }
}

#[test]
fn percentile_population_is_not_the_example_cap() {
    let mut facts = Vec::new();
    for id in 1..=100u16 {
        let i = u64::from(id);
        facts.push(packet(2 * i, 1000, false, &message(id, 0x0100)));
        facts.push(packet(2 * i + 1, 1000 + i, true, &message(id, 0x8180)));
    }
    let full = export(facts);
    let u = diagnose(Some(&full), None).unwrap().udp.unwrap();
    assert_eq!(
        (u.matched_pairs, u.noerror_zero_answers, u.examples.len()),
        (100, 100, 32)
    );
    assert_eq!(u.examples[0].query_fact_id, "200");
    let times = u.elapsed_ms.unwrap();
    assert_eq!((times.p50, times.p95, times.p99), (50, 95, 99));
}

#[test]
#[ignore = "offline throughput sample; run with --release --ignored --nocapture"]
fn large_saved_window() {
    const PAIRS: usize = 2048;
    let mut window: Value = serde_json::from_str(UDP).unwrap();
    let example = window["facts"].take();
    let mut facts = Vec::with_capacity(2 * PAIRS);
    for i in 0..PAIRS {
        for (j, frame) in example.as_array().unwrap().iter().enumerate() {
            let mut frame = frame.clone();
            frame["id"] = json!(2 * i + j + 1);
            frame["kind"]["sk_cookie"] = json!(i + 1);
            facts.push(frame);
        }
    }
    window["debug_summary"]["accepted_facts"] = json!(facts.len());
    for path in [
        "/capture/retained",
        "/capture/received",
        "/capture/kernel/matched",
    ] {
        *window.pointer_mut(path).unwrap() = json!(facts.len().to_string());
    }
    window["facts"] = Value::Array(facts);
    let text = window.to_string();
    drop(window);
    let read = || {
        let u = diagnose(Some(std::hint::black_box(&text)), None)
            .unwrap()
            .udp
            .unwrap();
        assert_eq!((u.matched_pairs, u.examples.len()), (PAIRS, 32));
        assert_eq!(u.elapsed_ms.unwrap().p99, 23);
    };
    read();
    let mut samples = [Duration::ZERO; 7];
    for elapsed in &mut samples {
        let now = std::time::Instant::now();
        read();
        *elapsed = now.elapsed();
    }
    samples.sort();
    eprintln!(
        "{} bytes, {} facts, median of 7: {:?}",
        text.len(),
        2 * PAIRS,
        samples[3]
    );
}

#[test]
fn loss_running_and_empty_are_distinct_from_no_problem() {
    let mut v: Value = serde_json::from_str(UDP).unwrap();
    v["capture"]["state"] = json!("running");
    v["capture"]["final_accounted"] = json!(false);
    assert_eq!(
        diagnose(Some(&v.to_string()), None).unwrap().assessment,
        Assessment::Gaps
    );
    v["capture"]["state"] = json!("stopped");
    v["capture"]["final_accounted"] = json!(true);
    v["capture"]["incomplete"] = json!(true);
    v["capture"]["kernel"]["matched"] = json!("3");
    v["capture"]["kernel"]["ring_dropped"] = json!("1");
    let report = diagnose(Some(&v.to_string()), Some(TCP)).unwrap();
    assert_eq!(report.assessment, Assessment::Gaps);
    assert_eq!(report.udp.unwrap().matched_pairs, 1);
    let mut empty: Value = serde_json::from_str(UDP).unwrap();
    empty["facts"] = json!([]);
    empty["debug_summary"]["accepted_facts"] = json!(0);
    assert_eq!(
        diagnose(Some(&empty.to_string()), None).unwrap().assessment,
        Assessment::NoObservations
    );
    empty["rejected_facts"] = json!([{"id":1,"reason":"before_window_start"}]);
    empty["debug_summary"]["rejected_facts"] = json!(1);
    assert_eq!(
        diagnose(Some(&empty.to_string()), None).unwrap().assessment,
        Assessment::Gaps
    );
}

#[test]
fn only_an_unconfirmed_failure_can_preserve_a_tail_beyond_retained() {
    let mut v: Value = serde_json::from_str(UDP).unwrap();
    for field in [
        "/capture/retained",
        "/capture/received",
        "/capture/kernel/matched",
    ] {
        *v.pointer_mut(field).unwrap() = json!("0");
    }
    v["capture"]["incomplete"] = json!(true);
    for (state, final_accounted) in [("running", false), ("failed", true), ("stopped", true)] {
        v["capture"]["state"] = json!(state);
        v["capture"]["final_accounted"] = json!(final_accounted);
        assert_eq!(
            diagnose(Some(&v.to_string()), None).unwrap_err(),
            InputError::InvalidUdp
        );
    }
    v["capture"]["state"] = json!("failed");
    v["capture"]["final_accounted"] = json!(false);
    let r = diagnose(Some(&v.to_string()), None).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    let u = r.udp.unwrap();
    assert!(u.window_exceeds_retained);
    assert_eq!(u.capture.retained, "0");
    assert_eq!((u.window_facts, u.matched_pairs), (2, 1));
}

#[test]
fn status_is_an_independent_check_not_a_replacement_snapshot() {
    let restart = include_str!("../../docs/fixtures/dns-evidence-status-restart-synthetic.json");
    let r = diagnose_with_status(Some(UDP), None, Some(restart)).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.udp.unwrap().matched_pairs, 1);
    let check = r.status_check.unwrap();
    assert_eq!(check.status.run_id, "synthetic-2");
    assert!(check.differing_fields.contains(&"run_id"));
    let mut v: Value = serde_json::from_str(UDP).unwrap();
    let status = v["capture"].take();
    let compare =
        |s: &Value| diagnose_with_status(Some(UDP), Some(TCP), Some(&s.to_string())).unwrap();
    let r = compare(&status);
    assert_eq!(r.assessment, Assessment::Observed);
    let check = r.status_check.unwrap();
    assert!(check.same_metadata && check.differing_fields.is_empty());
    for (field, key, value) in [
        ("run_id", "run_id", json!("synthetic-2")),
        ("scope_sha256", "cgroup", json!("/another/private-name")),
        ("udp_port", "udp_port", json!(5353)),
        ("incomplete", "incomplete", json!(true)),
    ] {
        let mut changed = status.clone();
        changed[key] = value;
        let r = compare(&changed);
        assert_eq!(r.assessment, Assessment::Gaps);
        assert!(!serde_json::to_string(&r).unwrap().contains("private-name"));
        let check = r.status_check.unwrap();
        assert!(!check.same_metadata);
        assert_eq!(check.differing_fields, [field]);
        let u = r.udp.unwrap();
        assert_eq!(u.capture.run_id, "synthetic-1");
        assert_eq!(u.matched_pairs, 1);
    }
    let mut next = status;
    next["state"] = json!("running");
    next["final_accounted"] = json!(false);
    next["received"] = json!("3");
    let r = compare(&next);
    assert_eq!(
        r.status_check.unwrap().differing_fields,
        ["state", "final_accounted", "received"]
    );
    assert_eq!(r.udp.unwrap().capture.received, "2");
    assert_eq!(
        diagnose_with_status(None, Some(TCP), Some(&next.to_string())).unwrap_err(),
        InputError::InvalidStatus
    );
}

#[test]
fn tcp_bounds_are_per_direction_not_the_union_of_both_maps() {
    let mut v: Value = serde_json::from_str(TCP).unwrap();
    let row = v["connections"][0].clone();
    v["connections"] = json!([]);
    v["incomplete"] = json!(true);
    for cookie in 1..=128u64 {
        let mut item = row.clone();
        item["socket_cookie"] = json!(cookie.to_string());
        let absent = if cookie <= 64 { "responses" } else { "queries" };
        item[absent] = json!({"outcome":"not_observed","frames":[]});
        v["connections"].as_array_mut().unwrap().push(item);
    }
    let r = diagnose(None, Some(&v.to_string())).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    let t = r.tcp.unwrap();
    assert_eq!(
        (t.connections, t.candidate_pairs, t.gap_examples.len()),
        (128, 0, 32)
    );
    assert_eq!((t.gaps.query_only, t.gaps.response_only), (128, 128));
    assert_eq!(t.direction_gaps.len(), 128);
    assert_eq!(t.direction_gaps[63].responses, "not_observed");
    assert_eq!(t.direction_gaps[64].queries, "not_observed");
    assert_eq!(t.direction_gaps[127].connection_index, 127);
    assert!(
        t.gap_examples
            .iter()
            .any(|g| g.reason == GapReason::ResponseOnly)
    );
    v["connections"][64]["queries"] = json!({"outcome":"framed","frames":[]});
    assert_eq!(
        diagnose(None, Some(&v.to_string())).unwrap_err(),
        InputError::InvalidTcp
    );
}

#[test]
fn tcp_incomplete_directions_are_not_proof_of_silence() {
    let mut v: Value = serde_json::from_str(TCP).unwrap();
    v["connections"][0]["responses"] = json!({"outcome":"partial_frame","frames":[]});
    assert_eq!(
        diagnose(None, Some(&v.to_string())).unwrap_err(),
        InputError::InvalidTcp
    );
    v["incomplete"] = json!(true);
    let report = diagnose(Some(UDP), Some(&v.to_string())).unwrap();
    assert_eq!(report.assessment, Assessment::Gaps);
    let tcp = report.tcp.unwrap();
    assert_eq!(tcp.response_outcomes["partial_frame"], 1);
    assert_eq!((tcp.messages.queries, tcp.candidate_pairs), (2, 0));
    let mut v: Value = serde_json::from_str(TCP).unwrap();
    v["connections"][0]["responses"]["frames"][0]["question_class"] = json!(3);
    let t = diagnose(None, Some(&v.to_string())).unwrap().tcp.unwrap();
    assert_eq!((t.candidate_pairs, t.gaps.question_mismatch), (1, 1));
    let gap = &t.gap_examples[0];
    assert_eq!(gap.reason, GapReason::QuestionMismatch);
    assert_eq!(
        (gap.connection_index, gap.query, gap.response),
        (Some(0), Some(1), Some(0))
    );
    v["connections"][0]["responses"]["frames"][0]["message_id"] = json!(29713);
    let t = diagnose(None, Some(&v.to_string())).unwrap().tcp.unwrap();
    assert_eq!(
        (t.candidate_pairs, t.gaps.ambiguous_id, t.gaps.query_only),
        (0, 1, 1)
    );
    let repeated = t
        .gap_examples
        .iter()
        .find(|g| g.reason == GapReason::AmbiguousId)
        .unwrap();
    assert_eq!(
        (repeated.response, repeated.repeated_response),
        (Some(0), Some(1))
    );
}

#[test]
fn normalized_segments_keep_the_observation_clock_and_require_complete_groups() {
    for ipv6 in [true, false] {
        let mut facts = Vec::new();
        for response in [false, true] {
            for index in 0..2u16 {
                let id = 1 + u64::from(index) + 2 * u64::from(response);
                let bytes = message(300 + index, if response { 0x8180 } else { 0x0100 });
                let mut f = packet(id, if response { 13 } else { 10 }, response, &bytes);
                let FactKind::PacketMeta(p) = &mut f.kind else {
                    unreachable!()
                };
                if ipv6 {
                    p.l3_proto = 0x86dd;
                    p.tot_len += 20;
                }
                p.sk_cookie = Some(u64::MAX);
                p.udp_offload = Some(UdpOffloadSegment {
                    aggregate_id: u64::MAX - u64::from(response),
                    aggregate_payload_len: 2 * bytes.len() as u32,
                    segment_index: index,
                    segment_count: 2,
                    segment_size: bytes.len() as u16,
                    ip_header_len: if ipv6 { 40 } else { 20 },
                });
                assert!(p.udp_offload.unwrap().matches_packet(p));
                facts.push(f);
            }
        }
        let full = export(facts);
        let u = diagnose(Some(&full), None).unwrap().udp.unwrap();
        assert_eq!((u.matched_pairs, u.pairs_with_aggregate_time), (2, 2));
        assert!(
            u.examples
                .iter()
                .all(|p| p.elapsed_ms == 3 && p.query_from_aggregate && p.response_from_aggregate)
        );
        let mut v: Value = serde_json::from_str(&full).unwrap();
        v["facts"].as_array_mut().unwrap().pop();
        v["debug_summary"]["accepted_facts"] = json!(3);
        assert_eq!(
            diagnose(Some(&v.to_string()), None).unwrap_err(),
            InputError::InvalidUdp
        );
    }
}

#[test]
fn inconsistent_counters_and_noncanonical_inputs_are_rejected() {
    for (path, bad) in [
        ("/capture/retained", json!("1")),
        ("/capture/udp_port", json!(5353)),
        ("/capture/run_id", json!("bad\nrun")),
        ("/debug_summary/accepted_facts", json!(1)),
        ("/facts/1/id", json!(1)),
        ("/facts/0/kind/netns", json!(0)),
        ("/facts/0/kind/tcp_flags", json!(1)),
        ("/facts/0/kind/seq", json!(1)),
        ("/facts/0/kind/dir", json!("local_to_remote")),
        ("/facts/0/kind/payload_bytes/2", json!([2, 1])),
        ("/facts/0/kind/remote_port", json!(65536 + 53)),
        ("/facts/0/kind/payload_byte0", json!(0)),
        ("/facts/0/kind/payload_bytes/2/offset", json!(3)),
        ("/facts/0/kind/payload_bytes/2/value", json!(257)),
    ] {
        let mut v: Value = serde_json::from_str(UDP).unwrap();
        *v.pointer_mut(path).unwrap() = bad;
        assert_eq!(
            diagnose(Some(&v.to_string()), None).unwrap_err(),
            InputError::InvalidUdp,
            "{path}"
        );
    }
    let duplicate = UDP.replacen("\"session\": 1", "\"session\": 1, \"session\": 1", 1);
    assert_eq!(
        diagnose(Some(&duplicate), None).unwrap_err(),
        InputError::InvalidUdp
    );
    for (path, bad) in [
        ("/kind", json!("other")),
        ("/counters/missing_cookie", json!(1)),
        ("/connections/0/socket_cookie", json!("001")),
        ("/connections/0/responses/frames/0/header_rcode", json!(16)),
        ("/connections/0/responses/outcome", json!("partial_frame")),
        ("/connections/0/responses/outcome", json!("private-value")),
    ] {
        let mut v: Value = serde_json::from_str(TCP).unwrap();
        *v.pointer_mut(path).unwrap() = bad;
        assert_eq!(
            diagnose(None, Some(&v.to_string())).unwrap_err(),
            InputError::InvalidTcp,
            "{path}"
        );
    }
}
