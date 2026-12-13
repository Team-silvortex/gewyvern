use super::lookup;
use crate::flow::{ProgramFlow, ProgramStageKind};
use crate::ir::Socks5FrameKind::*;
use crate::ledger::{FactEnvelope, FactKind};

// Verify the entire ordered path on one client connection. In particular,
// a refusal in isolation says nothing about the selected method.
pub(super) fn qualified(operation: &str, flow: &ProgramFlow, facts: &[FactEnvelope]) -> bool {
    let frames: &[_] = match operation {
        "socks5_session" => &[OfferNone, SelectNone, ConnectRequest, ConnectSuccess],
        "socks5_denied" => &[OfferNone, SelectNone, ConnectRequest, ConnectDenied],
        "socks5_auth" => &[
            OfferPassword,
            SelectPassword,
            AuthRequest,
            AuthOk,
            ConnectRequest,
            ConnectSuccess,
        ],
        "socks5_auth_denied" => &[OfferPassword, SelectPassword, AuthRequest, AuthDenied],
        "socks5_auth_connect_denied" => &[
            OfferPassword,
            SelectPassword,
            AuthRequest,
            AuthOk,
            ConnectRequest,
            ConnectDenied,
        ],
        _ => return true,
    };
    if flow.transport_flows.len() != 1 {
        return false;
    }
    let mut packets = flow
        .stages
        .iter()
        .filter(|s| s.kind == ProgramStageKind::PacketObserved);
    let mut previous = None;
    for frame in frames {
        let Some(stage) = packets.next() else {
            return false;
        };
        let Some(fact) = lookup(facts, stage.at) else {
            return false;
        };
        let FactKind::PacketMeta(p) = &fact.kind else {
            return false;
        };
        let (Some(cookie), Some(port)) = (p.sk_cookie, p.local_port) else {
            return false;
        };
        let key = (fact.session.0, p.netns, cookie, p.l3_proto, port);
        if cookie == 0
            || port == 0
            || !frame.matches(p)
            || previous.is_some_and(|(k, ts)| k != key || ts > fact.ts)
        {
            return false;
        }
        previous = Some((key, fact.ts));
    }
    true
}
