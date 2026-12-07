use crate::flow::{FlowSnapshot, ProgramFlow};
use crate::ledger::{FactEnvelope, FactId, FactKind, PacketDir, PacketMetaFact};
use std::collections::BTreeMap;

mod renew;
pub(super) use renew::mark_uncertain_renew_replies;

const MAX_OBSERVED_XIDS: usize = 64;

pub(super) enum Exchange {
    Request,
    Renew,
    Rebind,
}

impl Exchange {
    pub(super) fn for_operation(operation: &str) -> Option<Self> {
        match operation {
            "dhcpv6_request" => Some(Self::Request),
            "dhcpv6_renew" => Some(Self::Renew),
            "dhcpv6_rebind" => Some(Self::Rebind),
            _ => None,
        }
    }

    pub(super) fn observed(
        self,
        flow: &ProgramFlow,
        transports: &[FlowSnapshot],
        facts: &[FactEnvelope],
    ) -> bool {
        let (message, phase) = match self {
            Self::Request => (3, "send_request"),
            Self::Renew => (5, "send_renew"),
            Self::Rebind => (6, "send_rebind"),
        };
        let [id] = flow.transport_flows.as_slice() else {
            return false;
        };
        let Ok(idx) = transports.binary_search_by_key(id, |t| t.id) else {
            return false;
        };
        let mut observed = BTreeMap::new();
        for id in &transports[idx].evidence.packet_facts {
            let idx = facts.partition_point(|f| f.id < *id);
            let Some(f) = facts.get(idx).filter(|f| f.id == *id) else {
                return false;
            };
            if facts.get(idx + 1).is_some_and(|next| next.id == *id) {
                return false;
            }
            let FactKind::PacketMeta(p) = &f.kind else {
                return false;
            };
            let Some(cookie) = client_cookie(p) else {
                continue;
            };
            let Some([kind, a, b, c]) = header(p) else {
                // An unknown outbound transaction could reuse any previously seen XID.
                if p.dir == PacketDir::Egress {
                    return false;
                }
                continue;
            };
            let key = (f.session.0, p.netns, cookie, [a, b, c]);
            match p.dir {
                PacketDir::Egress => {
                    if observed.len() == MAX_OBSERVED_XIDS && !observed.contains_key(&key) {
                        return false;
                    }
                    let request = kind == message && has_phase(flow, *id, phase);
                    // A retransmission is fine; use by another message type stays ambiguous.
                    let first = observed.entry(key).or_insert(request.then_some(f.ts));
                    if !request {
                        *first = None;
                    }
                }
                PacketDir::Ingress
                    if kind == 7
                        && has_phase(flow, *id, "receive_reply")
                        && matches!(observed.get(&key), Some(Some(ts)) if *ts <= f.ts) =>
                {
                    return true;
                }
                _ => {}
            }
        }
        false
    }
}

fn has_phase(flow: &ProgramFlow, id: FactId, phase: &str) -> bool {
    let start = flow.stages.partition_point(|s| s.at < id);
    flow.stages[start..]
        .iter()
        .take_while(|s| s.at == id)
        .any(|s| s.phase.as_deref() == Some(phase) && !s.reply_attribution_uncertain)
}

fn client_cookie(p: &PacketMetaFact) -> Option<u64> {
    if (p.l3_proto, p.l4_proto, p.local_port, p.remote_port) != (0x86dd, 17, Some(546), Some(547))
        || p.netns == 0
    {
        return None;
    }
    p.sk_cookie.filter(|c| *c != 0)
}

fn header(p: &PacketMetaFact) -> Option<[u8; 4]> {
    if p.tot_len < 52 {
        return None;
    }
    let mut bytes = [None; 4];
    let mut merge = |offset: usize, value: u8| {
        let slot = &mut bytes[offset];
        if slot.is_some_and(|old| old != value) {
            return None;
        }
        *slot = Some(value);
        Some(())
    };
    if let Some(word) = p.payload_prefix4 {
        for (i, b) in word.to_be_bytes().into_iter().enumerate() {
            merge(i, b)?;
        }
    }
    if let Some(word) = p.payload_prefix2 {
        for (i, b) in word.to_be_bytes().into_iter().enumerate() {
            merge(i, b)?;
        }
    }
    if let Some(b) = p.payload_byte0 {
        merge(0, b)?;
    }
    if let Some(b) = p.payload_byte1 {
        merge(1, b)?;
    }
    for (&i, &b) in p.payload_bytes.range(..4) {
        merge(usize::from(i), b)?;
    }
    Some([bytes[0]?, bytes[1]?, bytes[2]?, bytes[3]?])
}
