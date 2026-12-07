use super::{client_cookie, header};
use crate::flow::{ProgramFlow, ProgramOperation};
use crate::ledger::{FactEnvelope, FactKind, PacketDir};
use std::collections::{BTreeMap, BTreeSet};

#[derive(PartialEq)]
enum Owner {
    Socket(u64),
    // A further Reply does not disambiguate competing sends or duplicate delivery.
    Ambiguous,
}

/// Facts are in capture ID order. Only the retained window can establish an overlap.
pub(in crate::export::protocol_ir) fn mark_uncertain_renew_replies(
    flows: &mut [ProgramFlow],
    facts: &[FactEnvelope],
) {
    let is_renew = |f: &ProgramFlow| matches!(&f.operation, ProgramOperation::Custom(op) if op == "dhcpv6_renew");
    if !flows.iter().any(is_renew) {
        return;
    }
    let mut pending = BTreeMap::new();
    let mut uncertain = BTreeSet::new();
    for f in facts {
        let FactKind::PacketMeta(p) = &f.kind else {
            continue;
        };
        let (Some(endpoint), Some(cookie)) = (p.dhcpv6_endpoint, client_cookie(p)) else {
            continue;
        };
        let Some([kind, a, b, c]) = header(p) else {
            continue;
        };
        let key = (f.session.0, p.netns, endpoint, [a, b, c]);
        match (p.dir, kind) {
            (PacketDir::Egress, 5) => {
                let owner = pending.entry(key).or_insert(Owner::Socket(cookie));
                if *owner != Owner::Socket(cookie) {
                    *owner = Owner::Ambiguous;
                }
            }
            (PacketDir::Ingress, 7) => match pending.get(&key) {
                Some(Owner::Ambiguous) => {
                    uncertain.insert(f.id);
                }
                Some(Owner::Socket(owner)) if *owner == cookie => {
                    pending.remove(&key);
                }
                _ => {}
            },
            _ => {}
        }
    }
    if !uncertain.is_empty() {
        for flow in flows.iter_mut().filter(|f| is_renew(f)) {
            for stage in &mut flow.stages {
                if stage.phase.as_deref() == Some("receive_reply") && uncertain.contains(&stage.at)
                {
                    stage.reply_attribution_uncertain = true;
                }
            }
        }
    }
}
