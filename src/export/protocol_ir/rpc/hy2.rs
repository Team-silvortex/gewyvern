use super::{FactEnvelope, ProgramFlow, RpcFrameKind, endpoint, lookup};
use crate::ledger::{FactKind, PacketDir, QuicFrameType};
use std::collections::BTreeSet;

// Single authentication exchange per retained connection. Never let a
// generic STREAM, a different stream's status, or an early close complete it.
pub(super) fn qualified(operation: &str, flow: &ProgramFlow, facts: &[FactEnvelope]) -> bool {
    use RpcFrameKind::*;
    let tcp = operation.starts_with("hy2_tcp");
    let udp = operation.starts_with("hy2_udp");
    let need_close = operation.contains("close");
    let mut auth = None;
    let mut accepted = false;
    let mut ready = false;
    let mut pending = BTreeSet::new();
    for stage in &flow.stages {
        let kind = match stage.phase.as_deref() {
            Some("send_auth_request_stream") => Some(Hy2AuthRequest),
            Some("receive_auth_ok_stream") => Some(Hy2AuthResponse),
            Some("send_tcp_request_stream") if tcp => Some(Hy2TcpRequest),
            Some("receive_tcp_response_stream") if tcp => Some(Hy2TcpResponse),
            Some("send_udp_relay_datagram") if udp => Some(Hy2UdpSend),
            Some("receive_udp_relay_datagram") if udp => Some(Hy2UdpReceive),
            Some("receive_close") => None,
            _ => continue,
        };
        let Some(fact) = lookup(facts, stage.at) else {
            return false;
        };
        let Some(peer) = endpoint(fact) else {
            return false;
        };
        if peer.remote != 443 || peer.local == 0 {
            return false;
        }
        if let Some((ep, _, last)) = auth
            && (peer != ep || fact.ts < last)
        {
            return false;
        }
        let Some(kind) = kind else {
            return ready
                && need_close
                && matches!(&fact.kind,FactKind::QuicMeta(q) if q.dir==PacketDir::Ingress
                && !q.long_header && q.packet_type.is_none() && q.frame_types.contains(&QuicFrameType::ConnectionClose));
        };
        let Some(frame) = kind.parse(&fact.kind) else {
            return false;
        };
        if kind == Hy2AuthRequest {
            if auth.is_some() {
                return false;
            }
            auth = Some((peer, frame.stream, fact.ts));
            continue;
        }
        let Some((_, stream, last)) = &mut auth else {
            continue;
        };
        *last = fact.ts;
        if kind == Hy2AuthResponse {
            if frame.stream != *stream {
                continue;
            }
            if accepted || (udp && !frame.udp_enabled) {
                return false;
            }
            accepted = true;
            ready = !tcp && !udp;
        } else if accepted {
            let key = if tcp {
                if frame.stream == *stream {
                    continue;
                }
                frame.stream
            } else {
                let Some(session) = frame.datagram_session else {
                    return false;
                };
                u64::from(session)
            };
            if matches!(kind, Hy2TcpRequest | Hy2UdpSend) {
                pending.insert(key);
                if pending.len() > 64 {
                    return false;
                }
            } else if pending.contains(&key) {
                ready = true;
            }
        }
        if ready && !need_close {
            return true;
        }
    }
    false
}
