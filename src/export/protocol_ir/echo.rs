use super::lookup;
use crate::flow::ProgramFlow;
use crate::ir::ControlPacketKind::*;
use crate::ledger::{FactEnvelope, FactKind};
use std::collections::BTreeMap;

pub(super) fn qualified(operation: &str, flow: &ProgramFlow, facts: &[FactEnvelope]) -> bool {
    let (request, reply) = match operation {
        "icmp_echo" => (IcmpEchoRequest, IcmpEchoReply),
        "icmpv6_echo" => (Icmpv6EchoRequest, Icmpv6EchoReply),
        _ => return true,
    };
    if flow.transport_flows.len() != 1 {
        return false;
    }
    let mut pending = BTreeMap::new();
    for stage in &flow.stages {
        let kind = match stage.phase.as_deref() {
            Some("send_echo_request") => request,
            Some("receive_echo_reply") => reply,
            _ => continue,
        };
        let Some(fact) = lookup(facts, stage.at) else {
            return false;
        };
        let FactKind::PacketMeta(packet) = &fact.kind else {
            return false;
        };
        let Some(cookie) = packet.sk_cookie.filter(|&c| c != 0) else {
            continue;
        };
        let Some(id_seq) = kind.echo_key(packet) else {
            return false;
        };
        let key = (fact.session.0, packet.netns, cookie, id_seq);
        if kind == request {
            if pending.len() >= 64 {
                return false;
            }
            // Repeated outstanding keys cannot identify a unique request.
            pending
                .entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some(fact.ts));
        } else if let Some(Some(sent)) = pending.get(&key)
            && *sent <= fact.ts
        {
            return true;
        }
    }
    false
}
