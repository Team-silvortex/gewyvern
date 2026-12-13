use super::{
    BTreeMap, FactEnvelope, FactKind, FlowSnapshot, PacketDir, ProgramFlow, UdpMessageKind, lookup,
};

// Inspect all retained datagrams on this transport, not just the stages
// selected by this entry. Otherwise an earlier, different result can leave
// a phantom pending request for a later reply.
pub(super) fn qualified(
    flow: &ProgramFlow,
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
    kind: UdpMessageKind,
) -> bool {
    use UdpMessageKind::*;
    let (sent, received) = match kind {
        KerberosAs => ("send_as_request", "receive_as_reply"),
        KerberosTgs => ("send_tgs_request", "receive_tgs_reply"),
        KerberosAsError => ("send_as_request", "receive_error"),
        RadiusAccess => ("send_access_request", "receive_access_accept"),
        RadiusDenied => ("send_access_request", "receive_access_reject"),
        RadiusChallenge => ("send_access_request", "receive_access_challenge"),
        _ => return false,
    };
    let [id] = flow.transport_flows.as_slice() else {
        return false;
    };
    let Ok(index) = transports.binary_search_by_key(id, |t| t.id) else {
        return false;
    };
    let observed = |at, phase: &str| {
        let start = flow.stages.partition_point(|s| s.at < at);
        flow.stages[start..]
            .iter()
            .take_while(|s| s.at == at)
            .any(|s| s.phase.as_deref() == Some(phase))
    };
    let mut pending = BTreeMap::new();
    for &id in &transports[index].evidence.packet_facts {
        let Some(fact) = lookup(facts, id) else {
            return false;
        };
        let FactKind::PacketMeta(p) = &fact.kind else {
            return false;
        };
        let Some(header) = kind.identity_observation(p) else {
            continue;
        };
        let Some(cookie) = p.sk_cookie.filter(|&c| c != 0) else {
            continue;
        };
        // RADIUS has an 8-bit Identifier. Kerberos has no common clear
        // transaction ID for a reply or error. Overlaps stay ambiguous for
        // this window; an opaque retransmission cannot resolve them.
        let key = (
            fact.session.0,
            p.netns,
            cookie,
            p.l3_proto,
            p.local_port,
            header.identifier,
        );
        if p.dir == PacketDir::Egress {
            if let Some(slot) = pending.get_mut(&key) {
                *slot = None;
            } else if pending.len() < 64 {
                pending.insert(
                    key,
                    Some((fact.ts, header, header.selected && observed(id, sent))),
                );
            } else {
                return false;
            }
        } else if let Some(Some((ts, request, matched))) = pending.get(&key).copied()
            && ts <= fact.ts
            && header.answers(request)
        {
            pending.remove(&key);
            if matched && header.selected && observed(id, received) {
                return true;
            }
        }
    }
    false
}
