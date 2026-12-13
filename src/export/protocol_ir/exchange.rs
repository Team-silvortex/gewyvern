use super::lookup;
use crate::flow::{FlowSnapshot, ProgramFlow};
mod identity;
use crate::ir::ControlPacketKind::*;
use crate::ir::{TunnelPacketKind, UdpMessageKind};
use crate::ledger::{FactEnvelope, FactKind, PacketDir, PacketMetaFact};
use std::collections::BTreeMap;

pub(super) fn qualified(
    operation: &str,
    flow: &ProgramFlow,
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
) -> bool {
    if let Some(kind) = UdpMessageKind::from_label(operation) {
        return udp(flow, transports, facts, kind);
    }
    match operation {
        "websocket_upgrade" => paired(
            flow,
            facts,
            "send_upgrade_request",
            "receive_switching_protocols",
            true,
            |request, p| {
                Some((
                    p.l3_proto,
                    p.local_port?,
                    crate::ir::TcpMessageKind::websocket_proof(request, p)?,
                ))
            },
        ),
        "gtpu_echo" => tunnel(
            flow,
            facts,
            TunnelPacketKind::GtpuEcho,
            "send_echo_request",
            "receive_echo_response",
        ),
        "wireguard_handshake" => tunnel(
            flow,
            facts,
            TunnelPacketKind::WireguardHandshake,
            "send_initiation",
            "receive_response",
        ),
        "wireguard_cookie" => tunnel(
            flow,
            facts,
            TunnelPacketKind::WireguardCookie,
            "send_initiation",
            "receive_cookie_reply",
        ),
        "icmp_echo" | "icmpv6_echo" => {
            let (request, reply) = if operation == "icmp_echo" {
                (IcmpEchoRequest, IcmpEchoReply)
            } else {
                (Icmpv6EchoRequest, Icmpv6EchoReply)
            };
            paired(
                flow,
                facts,
                "send_echo_request",
                "receive_echo_reply",
                false,
                |sent, p| (if sent { request } else { reply }).echo_key(p),
            )
        }
        _ => true,
    }
}

fn udp(
    flow: &ProgramFlow,
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
    kind: UdpMessageKind,
) -> bool {
    use UdpMessageKind::*;
    let (sent, received) = match kind {
        KerberosAs | KerberosTgs | KerberosAsError | RadiusAccess | RadiusDenied
        | RadiusChallenge => return identity::qualified(flow, transports, facts, kind),
        CoapGet => ("send_request", "receive_response"),
        CoapPost => ("send_request", "receive_created"),
        CoapPut => ("send_request", "receive_changed"),
        CoapDelete => ("send_request", "receive_deleted"),
        SsdpDiscovery => ("send_search", "receive_response"),
        SipRegister => ("send_register", "receive_ok"),
        SipInvite => ("send_invite", "receive_ok"),
        SipBye => ("send_bye", "receive_ok"),
        SsdpNotify | SipResponse | Sip4xx | Sip5xx | Sip6xx | SyslogUdp => return true, // one-way; gated by phase
        TftpRead => ("send_read_request", "receive_data"),
        TftpWrite => ("send_write_request", "receive_ack"),
        TftpError => ("send_read_request", "receive_error"),
    };
    // TFTP has no echoed request ID. Multiple pending requests on the
    // same client socket cannot be disambiguated by a server-selected TID.
    let retry = !matches!(kind, TftpRead | TftpWrite | TftpError);
    let matches = |wildcard| {
        paired(flow, facts, sent, received, retry, |request, p| {
            let dir = if request {
                PacketDir::Egress
            } else {
                PacketDir::Ingress
            };
            let mut key = kind.exchange_key(dir, p)?;
            if wildcard && !request {
                key = b"ssdp:all".to_vec();
            }
            Some((p.l3_proto, p.local_port?, key))
        })
    };
    matches(false) || (kind == SsdpDiscovery && matches(true))
}

fn tunnel(
    flow: &ProgramFlow,
    facts: &[FactEnvelope],
    kind: TunnelPacketKind,
    sent: &str,
    received: &str,
) -> bool {
    paired(flow, facts, sent, received, true, |request, p| {
        let dir = if request {
            PacketDir::Egress
        } else {
            PacketDir::Ingress
        };
        let id = kind.exchange_id(dir, p)?;
        Some((p.l3_proto, p.local_port?, id))
    })
}

// A flow can retain packet facts with inconsistent endpoints. The greeting,
// command and completion must describe the same client connection throughout.
pub(super) fn socket_ordered(flow: &ProgramFlow, facts: &[FactEnvelope], phases: &[&str]) -> bool {
    let mut progress = BTreeMap::new();
    for stage in &flow.stages {
        let Some(phase) = stage.phase.as_deref().filter(|name| phases.contains(name)) else {
            continue;
        };
        let Some(fact) = lookup(facts, stage.at) else {
            return false;
        };
        let FactKind::PacketMeta(p) = &fact.kind else {
            return false;
        };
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
        if phases.first() == Some(&phase) {
            if progress.len() >= 64 && !progress.contains_key(&key) {
                return false;
            }
            progress.insert(key, (1, fact.ts));
        } else if let Some((next, ts)) = progress.get_mut(&key)
            && phases.get(*next) == Some(&phase)
            && fact.ts >= *ts
        {
            *ts = fact.ts;
            *next += 1;
            if *next == phases.len() {
                return true;
            }
        }
    }
    false
}

fn paired<K: Ord>(
    flow: &ProgramFlow,
    facts: &[FactEnvelope],
    request_phase: &str,
    reply_phase: &str,
    allow_retransmit: bool,
    key_for: impl Fn(bool, &PacketMetaFact) -> Option<K>,
) -> bool {
    if flow.transport_flows.len() != 1 {
        return false;
    }
    let mut pending = BTreeMap::new();
    for stage in &flow.stages {
        let request = match stage.phase.as_deref() {
            Some(phase) if phase == request_phase => true,
            Some(phase) if phase == reply_phase => false,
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
        let Some(id_seq) = key_for(request, packet) else {
            return false;
        };
        let key = (fact.session.0, packet.netns, cookie, id_seq);
        if request {
            // Retries may reuse an outstanding key. They identify
            // the exchange, not a unique attempt or its latency.
            if let Some(sent) = pending.get_mut(&key) {
                if !allow_retransmit {
                    *sent = None;
                }
            } else if pending.len() < 64 {
                pending.insert(key, Some(fact.ts));
            } else {
                return false;
            }
        } else if let Some(Some(sent)) = pending.get(&key)
            && *sent <= fact.ts
        {
            return true;
        }
    }
    false
}
