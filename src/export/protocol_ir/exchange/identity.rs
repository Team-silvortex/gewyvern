use super::{
    FactEnvelope, FactKind, FlowSnapshot, PacketDir, ProgramFlow, Progress, TimingCollector,
    UdpPlan, incomplete, lookup,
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
    (sent, received): (&str, &str),
    mut timing: Option<&mut TimingCollector>,
) -> bool {
    let mut found = false;
    let [id] = flow.transport_flows.as_slice() else {
        return incomplete(timing, found);
    };
    let Ok(index) = transports.binary_search_by_key(id, |t| t.id) else {
        return incomplete(timing, found);
    };
    let observed = |at, phase: &str| {
        let start = flow.stages.partition_point(|s| s.at < at);
        flow.stages[start..]
            .iter()
            .take_while(|s| s.at == at)
            .any(|s| s.phase.as_deref() == Some(phase))
    };
    let Some(transaction) = &plan.transaction else {
        return incomplete(timing, found);
    };
    let mut pending = transaction.replies.rounds(transaction.policy);
    let mut buf = [0; UDP_MESSAGE_SAMPLE];
    for &id in &transports[index].evidence.packet_facts {
        let Some(fact) = lookup(facts, id) else {
            return incomplete(timing, found);
        };
        let FactKind::PacketMeta(p) = &fact.kind else {
            return incomplete(timing, found);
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
            return incomplete(timing, found);
        };
        let key = (fact.session.0, p.netns, cookie, p.l3_proto, fields);
        let marker =
            header
                .identifier
                .zip(header.marker)
                .map(|(id, value)| gewylang_ir::RoundMarker {
                    scope: (
                        fact.session.0,
                        p.netns,
                        cookie,
                        p.l3_proto,
                        p.local_port,
                        p.remote_port,
                    ),
                    round_id: u64::from(id),
                    value,
                });
        let visible = header.selected
            && observed(
                id,
                if p.dir == PacketDir::Egress {
                    sent
                } else {
                    received
                },
            );
        // A hidden outcome is intentional; a missing selected stage is a gap.
        if header.selected
            && !visible
            && let Some(timer) = timing.take()
        {
            timer.truncate();
        }
        if p.dir == PacketDir::Egress {
            if pending.request(key, fact.ts, header.code, visible, marker)
                == Progress::LimitExceeded
                && !pending.is_draining()
            {
                return incomplete(timing, found);
            }
        } else {
            let matched =
                pending.resolve(&key, fact.ts, header.code, marker, timing.as_deref_mut());
            if matched == Some(true) && visible {
                found = true;
                if timing.is_none() {
                    break;
                }
            }
        }
    }
    if let Some(timer) = timing {
        pending.finish_timing(timer);
    }
    found
}
