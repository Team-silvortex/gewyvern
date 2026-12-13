use super::{
    FactEnvelope, FactKind, FlowSnapshot, PacketDir, ProgramFlow, Progress, Transactions, UdpPlan,
    lookup,
};
use crate::ir::{UDP_MESSAGE_SAMPLE, UdpObservation};

// Inspect all retained datagrams on this transport, not just the stages
// selected by this entry. Otherwise an earlier, different result can leave
// a phantom pending request for a later reply.
pub(super) fn qualified(
    flow: &ProgramFlow,
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
    plan: &UdpPlan<'_>,
    sent: &str,
    received: &str,
) -> bool {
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
    let Some(transaction) = &plan.transaction else {
        return false;
    };
    let mut pending = Transactions::new(transaction.policy);
    let mut buf = [0; UDP_MESSAGE_SAMPLE];
    for &id in &transports[index].evidence.packet_facts {
        let Some(fact) = lookup(facts, id) else {
            return false;
        };
        let FactKind::PacketMeta(p) = &fact.kind else {
            return false;
        };
        let Some(observation @ UdpObservation::Identity(header)) =
            plan.kind.inspect(p.dir, p, &mut buf)
        else {
            continue;
        };
        let Some(cookie) = p.sk_cookie.filter(|&c| c != 0) else {
            continue;
        };
        // RADIUS has an 8-bit Identifier. Kerberos has no common clear
        // transaction ID for a reply or error. Overlaps stay ambiguous for
        // this window; an opaque retransmission cannot resolve them.
        let Some(fields) = transaction.project(p, &observation) else {
            return false;
        };
        let key = (fact.session.0, p.netns, cookie, p.l3_proto, fields);
        if p.dir == PacketDir::Egress {
            let selected = header.selected && observed(id, sent);
            if pending.request(key, fact.ts, (header, selected)) == Progress::LimitExceeded
                && !pending.is_draining()
            {
                return false;
            }
        } else if let Some((_, true)) =
            pending.reply(&key, fact.ts, |(request, _)| header.answers(*request))
            && header.selected
            && observed(id, received)
        {
            return true;
        }
    }
    false
}
