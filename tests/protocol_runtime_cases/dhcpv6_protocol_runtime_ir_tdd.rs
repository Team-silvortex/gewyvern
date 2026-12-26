use crate::package_fixture::EXPORT_CONTEXT;
use crate::support;

use gewyvern::dsl::compile_file;
use gewyvern::export::{ExportBundle, ProtocolIr};
use gewyvern::flow::ProgramOperation;
use gewyvern::ledger::{
    CpuId, FactEnvelope, FactId, FactKind, PacketDir, PacketMetaFact, SessionId,
};
use gewyvern::runtime::{RuntimeSession, SessionConfig};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};
use support::{route_fact, sock_lineage_fact};

fn dsl_fixture_path(name: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("dsl")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

#[test]
fn dhcpv6_solicit_runtime_path_materializes_ipv6_lease_ir() {
    let export = run_dhcpv6_path(
        "dhcpv6_solicit_path.gewy",
        0xd601,
        &[(PacketDir::Egress, 0x01), (PacketDir::Ingress, 0x02)],
    );

    assert_operation(&export, "dhcpv6_solicit");
    assert_stage(&export, "send_solicit");
    assert_stage(&export, "receive_advertise");

    let ir = protocol_ir(&export, "dhcpv6_solicit");
    assert_surface(
        ir,
        "dhcpv6",
        "solicit",
        "lease",
        "network-control-discovery",
    );
    assert_eq!(
        ir.semantics_category.as_deref(),
        Some("ipv6-lease-discovery-path")
    );
    assert_json_replay(&export);
}

#[test]
fn dhcpv6_request_runtime_path_materializes_reply_ir() {
    let export = run_dhcpv6_path(
        "dhcpv6_request_path.gewy",
        0xd602,
        &[(PacketDir::Egress, 0x03), (PacketDir::Ingress, 0x07)],
    );

    assert_operation(&export, "dhcpv6_request");
    assert_stage(&export, "send_request");
    assert_stage(&export, "receive_reply");

    let ir = protocol_ir(&export, "dhcpv6_request");
    assert_surface(
        ir,
        "dhcpv6",
        "request",
        "lease",
        "network-control-discovery",
    );
    assert_eq!(
        ir.semantics_category.as_deref(),
        Some("ipv6-lease-request-path")
    );
    assert_json_replay(&export);
}

#[test]
fn dhcpv6_request_runtime_ir_does_not_materialize_for_advertise() {
    let export = run_dhcpv6_path(
        "dhcpv6_request_path.gewy",
        0xd603,
        &[(PacketDir::Egress, 0x03), (PacketDir::Ingress, 0x02)],
    );

    assert_no_stage(&export, "receive_reply");
    assert_no_protocol_ir(&export, "dhcpv6_request");
    assert_json_replay(&export);
}

#[test]
fn dhcpv6_request_ir_requires_a_request_before_the_reply() {
    use PacketDir::{Egress, Ingress};
    for packets in [
        &[(Egress, 11), (Ingress, 7)][..],
        &[(Ingress, 7), (Egress, 3)],
    ] {
        let export = run_dhcpv6_path("dhcpv6_request_path.gewy", 0xd605, packets);
        assert_stage(&export, "receive_reply");
        assert_no_protocol_ir(&export, "dhcpv6_request");
        assert_json_replay(&export);
    }
    let recovered = run_dhcpv6_path(
        "dhcpv6_request_path.gewy",
        0xd605,
        &[(Egress, 11), (Ingress, 7), (Egress, 3), (Ingress, 7)],
    );
    protocol_ir(&recovered, "dhcpv6_request");
}

#[test]
fn request_ir_tracks_wire_xids_not_adjacent_stages() {
    check_xids(
        "dhcpv6_request_path.gewy",
        "dhcpv6_request",
        "send_request",
        3,
    );
}

#[test]
fn renew_ir_tracks_wire_xids_not_adjacent_stages() {
    check_xids("dhcpv6_renew_path.gewy", "dhcpv6_renew", "send_renew", 5);
}

#[test]
fn rebind_ir_tracks_wire_xids_not_adjacent_stages() {
    check_xids("dhcpv6_rebind_path.gewy", "dhcpv6_rebind", "send_rebind", 6);
}

fn check_xids(fixture: &str, operation: &str, phase: &str, msg: u8) {
    let binding = compile_file(&dsl_fixture_path(fixture)).unwrap();
    let config = SessionConfig::for_binding(binding).unwrap();
    let run = |turns: &[(u8, Option<u32>)]| {
        let mut session = RuntimeSession::start(config.clone()).unwrap();
        for (idx, &(kind, xid)) in turns.iter().enumerate() {
            let mut f = udp_payload_fact(
                idx as u64 + 1,
                23,
                if kind == 7 {
                    PacketDir::Ingress
                } else {
                    PacketDir::Egress
                },
                kind,
            );
            if let FactKind::PacketMeta(p) = &mut f.kind {
                p.payload_bytes.retain(|i, _| *i == 0);
                if let Some(xid) = xid {
                    for (i, b) in xid.to_be_bytes()[1..].iter().enumerate() {
                        p.payload_bytes.insert(i as u16 + 1, *b);
                    }
                }
            }
            session.ingest(f);
        }
        session.freeze(SystemTime::UNIX_EPOCH + Duration::from_secs(1));
        session.export_bundle_with_context(&EXPORT_CONTEXT)
    };
    let (a, b) = (Some(0x123456), Some(0x123457));
    // IR indexes operation kinds; it is not a counter of transactions or replies.
    for (turns, sends) in [
        (&[(msg, a), (7, a), (7, a)][..], 1),
        (&[(msg, a), (msg, a), (7, a), (7, a)][..], 2),
        (&[(msg, a), (7, a), (msg, b), (7, b)][..], 2),
    ] {
        let export = run(turns);
        let phases: Vec<_> = export
            .program_flows
            .iter()
            .flat_map(|f| &f.stages)
            .filter_map(|s| s.phase.as_deref())
            .collect();
        assert_eq!(phases.iter().filter(|&&p| p == phase).count(), sends);
        assert_eq!(phases.iter().filter(|&&p| p == "receive_reply").count(), 2);
        assert_eq!(
            export
                .protocol_ir
                .iter()
                .filter(|ir| ir.operation == operation)
                .count(),
            1
        );
    }
    for other in [3, 5, 6].into_iter().filter(|kind| *kind != msg) {
        assert_no_protocol_ir(&run(&[(other, a), (7, a)]), operation);
        assert_no_protocol_ir(&run(&[(msg, a), (other, a), (7, a)]), operation);
        // Even a delayed second reply to the earlier exchange cannot qualify the new send.
        let mut turns = vec![(other, a), (7, a), (msg, b), (7, a)];
        assert_no_protocol_ir(&run(&turns), operation);
        turns.push((7, b));
        protocol_ir(&run(&turns), operation);
    }
    // A previously matched operation masks later pending sends in whole-window IR.
    let overlapping = [(msg, a), (msg, a), (7, a), (msg, b), (7, a), (7, b)];
    protocol_ir(&run(&overlapping[..5]), operation);
    assert_no_protocol_ir(&run(&overlapping[2..5]), operation);
    protocol_ir(&run(&overlapping[2..]), operation);
    let new_first = [(7, a), (msg, b), (7, b), (7, a)];
    protocol_ir(&run(&new_first[..3]), operation);
    let after = run(&new_first);
    assert_eq!(
        after
            .protocol_ir
            .iter()
            .filter(|ir| ir.operation == operation)
            .count(),
        1
    );
    assert_stage(&after, "receive_reply");
    let tail = run(&new_first[3..]);
    assert_stage(&tail, "receive_reply");
    assert_no_protocol_ir(&tail, operation);
    for turns in [
        &[(msg, a), (11, b), (7, b)][..],
        &[(11, b), (7, b), (msg, a), (7, b), (msg, a)],
        &[(msg, a), (7, None)],
        &[(msg, None), (7, a)],
        &[(msg, a), (11, a), (7, a)],
        &[(11, a), (msg, a), (7, a)],
        &[(7, a), (msg, a), (7, b)],
    ] {
        let export = run(turns);
        assert_stage(&export, phase);
        assert_stage(&export, "receive_reply");
        assert_no_protocol_ir(&export, operation);
    }
    for turns in [
        &[(msg, a), (11, b), (7, b), (7, a)][..],
        &[(msg, a), (msg, b), (7, b)],
        &[(msg, a), (msg, a), (7, a)],
    ] {
        let export = run(turns);
        protocol_ir(&export, operation);
        assert_json_replay(&export);
    }
    for (count, matched) in [(64, true), (65, false)] {
        let mut turns: Vec<_> = (0..count).map(|id| (msg, Some(id))).collect();
        turns.push((7, Some(count - 1)));
        assert_eq!(
            run(&turns)
                .protocol_ir
                .iter()
                .any(|ir| ir.operation == operation),
            matched
        );
    }
}

#[test]
fn renew_ir_requires_the_requesting_socket_even_when_xid_and_ports_match() {
    let config = SessionConfig::for_binding(
        compile_file(&dsl_fixture_path("dhcpv6_renew_path.gewy")).unwrap(),
    )
    .unwrap();
    for local_reply in [false, true] {
        let mut session = RuntimeSession::start(config.clone()).unwrap();
        session.ingest(udp_payload_fact(1, 24, PacketDir::Egress, 5));
        session.ingest(udp_payload_fact(2, 23, PacketDir::Ingress, 7));
        if local_reply {
            session.ingest(udp_payload_fact(3, 24, PacketDir::Ingress, 7));
        }
        session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(100));
        let export = session.export_bundle_with_context(&EXPORT_CONTEXT);
        assert_eq!(export.flows.len(), 2);
        assert_stage(&export, "receive_reply");
        if local_reply {
            protocol_ir(&export, "dhcpv6_renew");
        } else {
            assert_no_protocol_ir(&export, "dhcpv6_renew");
        }
    }
}

#[test]
fn renew_reply_attribution_requires_visible_overlapping_endpoint_reuse() {
    let config = SessionConfig::for_binding(
        compile_file(&dsl_fixture_path("dhcpv6_renew_path.gewy")).unwrap(),
    )
    .unwrap();
    // (message, cookie, local endpoint, XID low byte); same endpoint tag across cookies
    // is possible only within this capture. Untagged old exports remain readable.
    let old = (5, 11, Some(8), 1);
    let new = (5, 12, Some(8), 1);
    let reply = (7, 12, Some(8), 1);
    let old_reply = (7, 11, Some(8), 1);
    let other = (5, 12, Some(9), 1);
    let next = (5, 12, Some(8), 2);
    let next_reply = (7, 12, Some(8), 2);
    let context = gewyvern::runtime::RuntimeExportContext::discover();
    let check = |wire: &[(u8, u64, Option<u64>, u8)], marked: &[u64], matched: bool| {
        let mut session = RuntimeSession::start(config.clone()).unwrap();
        for (idx, &(kind, cookie, tag, xid)) in wire.iter().enumerate() {
            let mut f = udp_payload_fact(
                idx as u64 + 1,
                cookie,
                if kind == 5 {
                    PacketDir::Egress
                } else {
                    PacketDir::Ingress
                },
                kind,
            );
            let FactKind::PacketMeta(p) = &mut f.kind else {
                unreachable!()
            };
            p.dhcpv6_endpoint = tag;
            p.payload_bytes.insert(3, xid);
            session.ingest(f);
        }
        session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(100));
        // Check discovery against its own snapshot, even on machines where
        // the installed catalog predates Renew. Only the checkout defines
        // the expected operation for these fixture bytes.
        let discovered = session.export_bundle();
        let export = session.export_bundle_with_context(&EXPORT_CONTEXT);
        let cached = session.into_export_bundle_with_context(&context);
        assert_eq!(cached.protocol_ir, discovered.protocol_ir);
        assert_eq!(cached.program_flows, discovered.program_flows);
        assert_eq!(cached.program_flows, export.program_flows);
        let mut uncertain: Vec<_> = export
            .program_flows
            .iter()
            .flat_map(|f| &f.stages)
            .filter(|s| s.reply_attribution_uncertain)
            .map(|s| s.at.0)
            .collect();
        uncertain.sort_unstable();
        assert_eq!(uncertain, marked);
        assert_eq!(
            export
                .protocol_ir
                .iter()
                .any(|p| p.operation == "dhcpv6_renew"),
            matched
        );
        let replayed = ExportBundle::from_json(&export.to_json()).unwrap();
        assert_eq!(replayed.protocol_ir, export.protocol_ir);
        assert_eq!(replayed.program_flows, export.program_flows);
        assert_eq!(replayed.facts, export.facts);
    };
    check(&[old, new, reply], &[3], false);
    check(&[old, new, reply, reply], &[3, 4], false);
    check(&[old, new, reply, next, next_reply], &[3], true);
    check(&[old, next, reply], &[], false);
    check(&[old, next, reply, next_reply], &[], true);
    check(&[old, other, old_reply, (7, 12, Some(9), 1)], &[], true);
    check(&[old, old_reply, new, reply], &[], true);
    check(&[new, new, reply], &[], true);
    check(&[new, reply], &[], true);
    check(
        &[(5, 11, None, 1), (5, 12, None, 1), (7, 12, None, 1)],
        &[],
        true,
    );
}

#[test]
fn request_ir_does_not_join_foreign_or_inconsistent_evidence() {
    let config = SessionConfig::for_binding(
        compile_file(&dsl_fixture_path("dhcpv6_request_path.gewy")).unwrap(),
    )
    .unwrap();
    let edits: &[fn(&mut PacketMetaFact)] = &[
        |p| p.netns += 1,
        |p| p.sk_cookie = Some(24),
        |p| p.payload_prefix4 = Some(0x07abcd00),
        |p| p.tot_len = 51,
    ];
    for edit in edits {
        let mut session = RuntimeSession::start(config.clone()).unwrap();
        session.ingest(udp_payload_fact(1, 23, PacketDir::Egress, 3));
        let mut reply = udp_payload_fact(2, 23, PacketDir::Ingress, 7);
        let FactKind::PacketMeta(p) = &mut reply.kind else {
            unreachable!()
        };
        edit(p);
        session.ingest(reply);
        session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(100));
        assert_no_protocol_ir(
            &session.export_bundle_with_context(&EXPORT_CONTEXT),
            "dhcpv6_request",
        );
    }
}

#[test]
fn dhcpv6_release_runtime_path_materializes_lifecycle_ir() {
    let export = run_dhcpv6_path(
        "dhcpv6_release_path.gewy",
        0xd604,
        &[(PacketDir::Egress, 0x08)],
    );

    assert_operation(&export, "dhcpv6_release");
    assert_stage(&export, "send_release");

    let ir = protocol_ir(&export, "dhcpv6_release");
    assert_surface(
        ir,
        "dhcpv6",
        "release",
        "lifecycle",
        "network-control-discovery",
    );
    assert_eq!(
        ir.semantics_category.as_deref(),
        Some("ipv6-lease-release-path")
    );
    assert_json_replay(&export);
}

#[test]
fn release_attempts_are_not_deduplicated_or_inferred_from_replies() {
    use PacketDir::{Egress, Ingress};
    for (packets, sends) in [
        (&[(Egress, 3), (Ingress, 7)][..], 0),
        (&[(Egress, 8), (Ingress, 7), (Egress, 8), (Ingress, 7)], 2),
    ] {
        let export = run_dhcpv6_path("dhcpv6_release_path.gewy", 0xd608, packets);
        let phases = export
            .program_flows
            .iter()
            .flat_map(|f| &f.stages)
            .filter_map(|s| s.phase.as_deref())
            .filter(|p| !matches!(*p, "bind" | "resolve_upstream"))
            .collect::<Vec<_>>();
        assert_eq!(phases, vec!["send_release"; sends]);
        assert_eq!(
            export
                .protocol_ir
                .iter()
                .any(|ir| ir.operation == "dhcpv6_release"),
            sends > 0
        );
    }
}

fn run_dhcpv6_path(fixture: &str, cookie: u64, packets: &[(PacketDir, u8)]) -> ExportBundle {
    let binding = compile_file(&dsl_fixture_path(fixture)).unwrap();
    let config = SessionConfig::for_binding(binding).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    session.ingest(sock_lineage_fact(1, cookie, 8701, "dhclient"));
    session.ingest(route_fact(2, cookie, 7));
    for (index, (dir, byte0)) in packets.iter().enumerate() {
        session.ingest(udp_payload_fact(3 + index as u64, cookie, *dir, *byte0));
    }
    session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(100));
    session.export_bundle_with_context(&EXPORT_CONTEXT)
}

fn udp_payload_fact(id: u64, cookie: u64, dir: PacketDir, byte0: u8) -> FactEnvelope {
    FactEnvelope {
        id: FactId(id),
        ts: SystemTime::UNIX_EPOCH + Duration::from_millis(id * 10),
        cpu: CpuId(0),
        ifindex: Some(2),
        session: SessionId(1),
        fragment_id: "udp_packet_meta_fragment".into(),
        kind: FactKind::PacketMeta(PacketMetaFact {
            udp_offload: None,
            dhcpv6_endpoint: None,
            netns: 1,
            sk_cookie: Some(cookie),
            dir,
            local_port: Some(546),
            remote_port: Some(547),
            payload_byte0: Some(byte0),
            payload_byte1: None,
            payload_prefix2: None,
            payload_prefix4: None,
            payload_byte4: None,
            payload_byte5: None,
            payload_byte9: None,
            payload_byte10: None,
            payload_byte13: None,
            payload_bytes: BTreeMap::from([
                (0, byte0),
                (1, 0xab),
                (2, 0xcd),
                (3, if byte0 == 11 { 0x10 } else { 0xef }),
            ]),
            l3_proto: 0x86dd,
            l4_proto: 17,
            tot_len: 180,
            tcp_flags: 0,
            seq: None,
            ack: None,
            window: None,
        }),
    }
}

fn assert_operation(export: &ExportBundle, operation: &str) {
    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom(operation.into())
    );
}

fn assert_surface(ir: &ProtocolIr, protocol: &str, entry: &str, shelf: &str, cluster: &str) {
    assert_eq!(ir.protocol, protocol);
    assert_eq!(ir.entry, entry);
    assert_eq!(ir.shelf_key.as_deref(), Some(shelf));
    assert_eq!(ir.cluster_key.as_deref(), Some(cluster));
}

fn assert_stage(export: &ExportBundle, phase: &str) {
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .any(|stage| stage.phase.as_deref() == Some(phase)),
        "missing stage {phase}"
    );
}

fn assert_no_stage(export: &ExportBundle, phase: &str) {
    assert!(
        export.program_flows[0]
            .stages
            .iter()
            .all(|stage| stage.phase.as_deref() != Some(phase)),
        "unexpected stage {phase}"
    );
}

fn assert_json_replay(export: &ExportBundle) {
    let replayed = ExportBundle::from_json(&export.to_json()).expect("export json should replay");
    assert_eq!(replayed.protocol_ir, export.protocol_ir);
}

fn assert_no_protocol_ir(export: &ExportBundle, operation: &str) {
    assert!(
        export
            .protocol_ir
            .iter()
            .all(|item| item.operation != operation),
        "unexpected protocol IR for {operation}"
    );
}

fn protocol_ir<'a>(export: &'a ExportBundle, operation: &str) -> &'a ProtocolIr {
    export
        .protocol_ir
        .iter()
        .find(|item| item.operation == operation)
        .expect("protocol IR should materialize")
}
