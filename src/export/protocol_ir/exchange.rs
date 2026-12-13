use super::lookup;
use crate::flow::{FlowSnapshot, ProgramFlow};
mod identity;
mod remote_storage;
use crate::ir::ControlPacketKind::*;
use crate::ir::{TunnelPacketKind, UDP_MESSAGE_SAMPLE, UdpMessageKind, UdpObservation};
use crate::ledger::{FactEnvelope, FactKind, PacketDir, PacketMetaFact};
use crate::program::UdpPlan;
use gewylang_contract::{RetryPolicy, TransactionPolicy};
use gewylang_ir::{KeyedSequence, ObservationPhases, Progress, TimingCollector, Transactions};

pub(super) fn qualified(
    operation: &str,
    flow: &ProgramFlow,
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
    udp: Option<&UdpPlan<'_>>,
    timing: Option<&mut TimingCollector>,
) -> bool {
    if let Some(plan) = udp {
        return plan.qualified(flow, transports, facts, timing);
    }
    match operation {
        "rdp_connect" | "rdp_denied" | "rdp_channel" | "smb_negotiate" | "smb_session"
        | "smb_tree" | "s3_list_buckets" | "s3_get_object" | "s3_head_object" | "s3_put_object"
        | "s3_delete_object" => remote_storage::qualified(operation, flow, transports, facts),
        "websocket_upgrade" => paired(
            flow,
            facts,
            "send_upgrade_request",
            "receive_switching_protocols",
            RetryPolicy::Coalesce,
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
                RetryPolicy::Ambiguous,
                |sent, p| (if sent { request } else { reply }).echo_key(p),
            )
        }
        _ => true,
    }
}

impl UdpPlan<'_> {
    fn qualified(
        &self,
        flow: &ProgramFlow,
        transports: &[FlowSnapshot],
        facts: &[FactEnvelope],
        mut timing: Option<&mut TimingCollector>,
    ) -> bool {
        use ObservationPhases::*;
        use UdpMessageKind::*;
        let kind = self.kind;
        let (sent, received) = match (kind, self.phases) {
            (SsdpNotify | SyslogUdp, Some(Send(phase)))
            | (SipResponse | Sip4xx | Sip5xx | Sip6xx, Some(Receive(phase))) => {
                return super::flow_has_phase(flow, phase);
            }
            (
                KerberosAs | KerberosTgs | KerberosAsError | RadiusAccess | RadiusDenied
                | RadiusChallenge,
                Some(Exchange { send, receive }),
            ) => {
                return identity::qualified(flow, transports, facts, self, (send, receive), timing);
            }
            (
                CoapGet | CoapPost | CoapPut | CoapDelete | SsdpDiscovery | SipRegister | SipInvite
                | SipBye | TftpRead | TftpWrite | TftpError,
                Some(Exchange { send, receive }),
            ) => (send, receive),
            _ => return false,
        };
        let Some(transaction) = &self.transaction else {
            return false;
        };
        let mut matches = |wildcard| {
            paired_with_timing(
                flow,
                facts,
                (sent, received),
                transaction.policy,
                timing.as_deref_mut(),
                |request, p| {
                    let dir = if request {
                        PacketDir::Egress
                    } else {
                        PacketDir::Ingress
                    };
                    let mut buf = [0; UDP_MESSAGE_SAMPLE];
                    let mut observation = kind.inspect(dir, p, &mut buf)?;
                    if wildcard && !request {
                        observation = UdpObservation::Ssdp(b"ssdp:all");
                    }
                    Some((p.l3_proto, transaction.project(p, &observation)?))
                },
            )
        };
        matches(false) || (kind == SsdpDiscovery && matches(true))
    }
}

fn tunnel(
    flow: &ProgramFlow,
    facts: &[FactEnvelope],
    kind: TunnelPacketKind,
    sent: &str,
    received: &str,
) -> bool {
    paired(
        flow,
        facts,
        sent,
        received,
        RetryPolicy::Coalesce,
        |request, p| {
            let dir = if request {
                PacketDir::Egress
            } else {
                PacketDir::Ingress
            };
            let id = kind.exchange_id(dir, p)?;
            Some((p.l3_proto, p.local_port?, id))
        },
    )
}

fn socket_key(fact: &FactEnvelope, p: &PacketMetaFact) -> Option<impl Ord + use<>> {
    Some((
        fact.session.0,
        p.netns,
        p.sk_cookie.filter(|&c| c != 0)?,
        p.l3_proto,
        p.l4_proto,
        p.local_port,
        p.remote_port,
    ))
}

pub(super) fn branch_outcomes(
    flow: &ProgramFlow,
    facts: &[FactEnvelope],
    plan: &gewylang_contract::BranchPlan,
    machine: &gewylang_ir::BranchMachine<'_>,
    fields: &crate::program::FieldProjection<'_>,
    timer: Option<&mut gewylang_ir::BranchTimingCollector<'_>>,
) -> gewylang_ir::BranchBatch {
    let mut matcher = machine.matcher();
    let mut batch = gewylang_ir::BranchBatch::default();
    let mut offset = 0;
    for group in flow.stages.chunk_by(|a, b| a.at == b.at) {
        let start = offset;
        offset += group.len();
        let Some(fact) = lookup(facts, group[0].at) else {
            batch.truncated = true;
            break;
        };
        let (key, time) = match plan.scope() {
            gewylang_contract::SequenceScope::Flow => (None, None),
            gewylang_contract::SequenceScope::Socket => {
                let FactKind::PacketMeta(p) = &fact.kind else {
                    continue;
                };
                let Some(key) = socket_key(fact, p) else {
                    continue;
                };
                (Some(key), Some(fact.ts))
            }
        };
        let candidates = group
            .iter()
            .enumerate()
            .filter(|(_, stage)| !stage.reply_attribution_uncertain)
            .filter_map(|(i, stage)| Some((start + i, stage.phase.as_deref()?)));
        if let Some(outcome) = matcher.observe_with_fields(key, time, candidates, |phase, field| {
            fields.read(fact, phase, field)
        }) {
            batch.outcomes.push(outcome);
            if plan.partition().is_empty() {
                break;
            }
        }
    }
    batch.truncated |= matcher.truncated();
    if let Some(timer) = timer {
        if batch.truncated {
            timer.truncate();
        }
        matcher.finish_timings(timer, &batch.outcomes, |index| {
            let stage = flow.stages.get(index)?;
            Some((stage.phase.as_deref()?, lookup(facts, stage.at)?.ts))
        });
    }
    batch
}

// A flow can retain packet facts with inconsistent endpoints. The greeting,
// command and completion must describe the same client connection throughout.
pub(super) fn socket_ordered(
    flow: &ProgramFlow,
    facts: &[FactEnvelope],
    phases: &[impl AsRef<str>],
    mut timing: Option<&mut TimingCollector>,
) -> bool {
    let mut progress = KeyedSequence::new(phases);
    let mut timed = KeyedSequence::timed(phases);
    let mut found = false;
    for stage in &flow.stages {
        let Some(phase) = stage
            .phase
            .as_deref()
            .filter(|name| phases.iter().any(|phase| phase.as_ref() == *name))
        else {
            continue;
        };
        let Some(fact) = lookup(facts, stage.at) else {
            return incomplete(timing, found);
        };
        let FactKind::PacketMeta(p) = &fact.kind else {
            return incomplete(timing, found);
        };
        let Some(key) = socket_key(fact, p) else {
            continue;
        };
        let step = match timing.as_deref_mut() {
            Some(timer) => timed.observe_timed(key, fact.ts, phase, timer),
            None => progress.observe(key, fact.ts, phase),
        };
        match step {
            Progress::Complete if timing.is_none() => return true,
            Progress::Complete => found = true,
            Progress::LimitExceeded => return incomplete(timing, found),
            Progress::Pending => {}
        }
    }
    if let Some(timer) = timing {
        timed.finish_timing(timer);
    }
    found
}

fn incomplete(timing: Option<&mut TimingCollector>, found: bool) -> bool {
    if let Some(timer) = timing {
        timer.truncate();
    }
    found
}

fn paired<K: Ord>(
    flow: &ProgramFlow,
    facts: &[FactEnvelope],
    request_phase: &str,
    reply_phase: &str,
    retry: RetryPolicy,
    key_for: impl Fn(bool, &PacketMetaFact) -> Option<K>,
) -> bool {
    paired_with_timing(
        flow,
        facts,
        (request_phase, reply_phase),
        retry.into(),
        None,
        key_for,
    )
}

fn paired_with_timing<K: Ord>(
    flow: &ProgramFlow,
    facts: &[FactEnvelope],
    (request_phase, reply_phase): (&str, &str),
    policy: TransactionPolicy,
    mut timing: Option<&mut TimingCollector>,
    key_for: impl Fn(bool, &PacketMetaFact) -> Option<K>,
) -> bool {
    let mut found = false;
    if flow.transport_flows.len() != 1 {
        return incomplete(timing, found);
    }
    let mut pending = Transactions::new(policy);
    for (index, stage) in flow.stages.iter().enumerate() {
        let request = match stage.phase.as_deref() {
            Some(phase) if phase == request_phase => true,
            Some(phase) if phase == reply_phase => false,
            _ => continue,
        };
        let Some(fact) = lookup(facts, stage.at) else {
            return incomplete(timing, found);
        };
        let FactKind::PacketMeta(packet) = &fact.kind else {
            return incomplete(timing, found);
        };
        let Some(cookie) = packet.sk_cookie.filter(|&c| c != 0) else {
            continue;
        };
        let Some(id_seq) = key_for(request, packet) else {
            return incomplete(timing, found);
        };
        let key = (fact.session.0, packet.netns, cookie, id_seq);
        // Consume even unselected pairs to preserve retry and reply semantics.
        // Only a pair supported by this exact branch can qualify the operation.
        let selected = if flow.partitions.is_none() && flow.outcome.is_none() {
            Some(0)
        } else {
            flow.branch_outcomes()
                .iter()
                .position(|o| o.stages.binary_search(&index).is_ok())
        };
        if request {
            if pending.request(key, fact.ts, selected) == Progress::LimitExceeded
                && !pending.is_draining()
            {
                return incomplete(timing, found);
            }
        } else if let Some(timer) = timing.as_deref_mut() {
            found |= pending.reply_timed(&key, fact.ts, timer);
        } else if pending.reply(&key, fact.ts, |_| true).flatten() == selected && selected.is_some()
        {
            return true;
        }
    }
    if let Some(timer) = timing {
        pending.finish_timing(timer);
    }
    found
}
