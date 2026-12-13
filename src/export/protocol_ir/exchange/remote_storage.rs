use super::{FactEnvelope, FactKind, FlowSnapshot, PacketDir, ProgramFlow, lookup, paired};
use crate::ir::TcpMessageKind;
use gewylang_contract::RetryPolicy;
use std::collections::BTreeMap;

pub(super) fn qualified(
    operation: &str,
    flow: &ProgramFlow,
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
) -> bool {
    let (sent, received) = match operation {
        "smb_negotiate" => ("send_negotiate", "receive_negotiate"),
        "smb_session" => ("send_session_setup", "receive_session_setup"),
        "smb_tree" => ("send_tree_connect", "receive_tree_connect"),
        "rdp_channel" => {
            return paired(
                flow,
                facts,
                "send_channel_data",
                "receive_channel_data",
                RetryPolicy::Coalesce,
                |_, p| Some((p.l3_proto, p.local_port?, TcpMessageKind::rdp_record(p)?.1)),
            );
        }
        _ => return ordered(operation, flow, transports, facts),
    };
    paired(
        flow,
        facts,
        sent,
        received,
        RetryPolicy::Ambiguous,
        |_, p| Some((p.l3_proto, p.local_port?, TcpMessageKind::smb_record(p)?.1)),
    )
}

// These entries have no independent transaction ID. Inspect the intervening
// transport facts too: a normal confirm consumes the request even in the
// denial template, and another HTTP request makes a final status ambiguous.
fn ordered(
    operation: &str,
    flow: &ProgramFlow,
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
) -> bool {
    let (sent, replies): (_, &[&str]) = match operation {
        "rdp_connect" => ("send_x224_connect", &["receive_x224_confirm"]),
        "rdp_denied" => (
            "send_x224_connect",
            &["receive_x224_disconnect", "receive_negotiation_failure"],
        ),
        "s3_list_buckets" => ("send_list_buckets", &["receive_response"]),
        "s3_get_object" => ("send_get_object", &["receive_response"]),
        "s3_head_object" => ("send_head_object", &["receive_response"]),
        "s3_put_object" => ("send_put_object", &["receive_response"]),
        "s3_delete_object" => ("send_delete_object", &["receive_response"]),
        _ => return false,
    };
    let [id] = flow.transport_flows.as_slice() else {
        return false;
    };
    let Ok(index) = transports.binary_search_by_key(id, |t| t.id) else {
        return false;
    };
    let rdp = operation.starts_with("rdp_");
    let mut pending = BTreeMap::new();
    for &at in &transports[index].evidence.packet_facts {
        let Some(fact) = lookup(facts, at) else {
            return false;
        };
        let FactKind::PacketMeta(p) = &fact.kind else {
            return false;
        };
        if TcpMessageKind::empty_payload(p) {
            continue;
        }
        let Some(cookie) = p.sk_cookie.filter(|&c| c != 0) else {
            continue;
        };
        let key = (
            fact.session.0,
            p.netns,
            cookie,
            p.l3_proto,
            p.local_port,
            p.remote_port,
        );
        let start = flow.stages.partition_point(|s| s.at < at);
        let mut phases = flow.stages[start..]
            .iter()
            .take_while(|s| s.at == at)
            .filter_map(|s| s.phase.as_deref());
        let reference = if rdp {
            TcpMessageKind::rdp_record(p).map(|(_, id)| id)
        } else {
            Some(0)
        };
        if p.dir == PacketDir::Egress {
            if pending.len() >= 64 || pending.contains_key(&key) {
                return false;
            }
            pending.insert(key, (fact.ts, reference, phases.any(|phase| phase == sent)));
            continue;
        }
        let matched = phases.any(|phase| replies.contains(&phase));
        if !rdp && !matched && TcpMessageKind::s3_interim(p) {
            continue;
        }
        if let Some((ts, request, true)) = pending.remove(&key)
            && matched
            && ts <= fact.ts
            && reference.is_some()
            && request == reference
        {
            return true;
        }
    }
    false
}
