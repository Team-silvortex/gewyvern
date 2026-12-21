use crate::package_fixture::Entry;
use crate::support::{route_fact, sock_lineage_fact};
use gewyvern::export::ExportBundle;
use gewyvern::flow::ProgramStageKind;
use gewyvern::ledger::{FactEnvelope, FactKind, PacketMetaFact};
use std::time::{Duration, SystemTime};

pub(super) fn edit(mut fact: FactEnvelope, f: impl FnOnce(&mut PacketMetaFact)) -> FactEnvelope {
    let FactKind::PacketMeta(p) = &mut fact.kind else {
        panic!("expected a packet")
    };
    f(p);
    fact
}

pub(super) fn byte(fact: &FactEnvelope, offset: u16, value: u8) -> FactEnvelope {
    edit(fact.clone(), |p| {
        p.payload_bytes.insert(offset, value);
    })
}

pub(super) fn check(
    entry: &Entry<'_>,
    facts: &[FactEnvelope],
    phases: &[&str],
    operation: Option<&str>,
) -> ExportBundle {
    let mut session = entry.start();
    session.ingest(sock_lineage_fact(1, 42, 0, "control"));
    session.ingest(route_fact(2, 42, 7));
    for fact in facts {
        session.ingest(fact.clone());
    }
    session.freeze(SystemTime::UNIX_EPOCH + Duration::from_secs(1));
    let export = session.into_export_bundle();
    let observed: Vec<_> = export
        .program_flows
        .iter()
        .flat_map(|flow| &flow.stages)
        .filter(|s| {
            matches!(
                s.kind,
                ProgramStageKind::PacketObserved | ProgramStageKind::DatagramObserved
            )
        })
        .map(|s| {
            let phase = s.phase.as_deref().unwrap();
            let expected = match (
                s.kind == ProgramStageKind::DatagramObserved,
                phase.starts_with("send_"),
            ) {
                (false, true) => "emit_payload",
                (false, false) => "receive_payload",
                (true, true) => "emit_datagram",
                (true, false) => "receive_datagram",
            };
            assert_eq!(s.phase_kind.as_deref(), Some(expected));
            phase
        })
        .collect();
    assert_eq!(observed, phases, "{facts:?}");
    assert_eq!(
        export
            .protocol_ir
            .iter()
            .map(|i| i.operation.as_str())
            .collect::<Vec<_>>(),
        operation.as_slice(),
        "{facts:?}"
    );
    let replay = ExportBundle::from_json(&export.to_json()).unwrap();
    assert_eq!(replay.reason_profile, export.reason_profile);
    assert_eq!(replay.program_flows, export.program_flows);
    assert_eq!(replay.protocol_ir, export.protocol_ir);
    export
}

#[test]
fn byte_control_changes_only_the_selected_payload_offset() {
    use crate::support::control::arp_packet_fact;
    use gewyvern::ledger::PacketDir::Egress;

    let request = arp_packet_fact(3, Egress, 1);
    let changed = byte(&request, 7, 2);
    assert_eq!(changed, arp_packet_fact(3, Egress, 2));
    assert_eq!(request, arp_packet_fact(3, Egress, 1));
}
