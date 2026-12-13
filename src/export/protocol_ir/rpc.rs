//! Stages say what each packet looked like. Only qualify exchanges whose
//! retained facts agree on the connection, time order and (when present) stream.
mod hy2;
use super::lookup;
use crate::flow::{FlowSnapshot, ProgramFlow};
use crate::ir::{RpcFrameKind, rpc::OtlpSignal};
use crate::ledger::{FactEnvelope, FactKind, PacketDir};
use std::collections::BTreeMap;
use std::time::SystemTime;

pub(super) fn qualified(
    operation: &str,
    flow: &ProgramFlow,
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
) -> bool {
    match operation {
        "hy2_auth"
        | "hy2_tcp_relay"
        | "hy2_udp_relay"
        | "hy2_close_observation"
        | "hy2_tcp_close_observation"
        | "hy2_udp_close_observation"
        | "hy2_tcp"
        | "hy2_udp"
        | "hy2_close"
        | "hy2_tcp_close"
        | "hy2_udp_close" => {
            flow.transport_flows.len() == 1 && hy2::qualified(operation, flow, facts)
        }
        "otlp_export_error" | "otlp_partial_success" => {
            let [id] = flow.transport_flows.as_slice() else {
                return false;
            };
            let Ok(index) = transports.binary_search_by_key(id, |t| t.id) else {
                return false;
            };
            otlp(operation, flow, &transports[index], facts)
        }
        "grpc_call"
        | "grpc_stream"
        | "grpc_status"
        | "http3_request"
        | "http3_server"
        | "http3_server_response"
        | "http3_close"
        | "http3_close_observation"
        | "http3_server_close"
        | "http3_server_close_observation" => {
            flow.transport_flows.len() == 1 && streams(operation, flow, facts)
        }
        _ => true,
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
struct Endpoint {
    session: u64,
    netns: u32,
    cookie: u64,
    local: u16,
    remote: u16,
}

fn endpoint(fact: &FactEnvelope) -> Option<Endpoint> {
    let (netns, cookie, local, remote) = match &fact.kind {
        FactKind::PacketMeta(p) => (p.netns, p.sk_cookie, p.local_port, p.remote_port),
        FactKind::QuicMeta(q) => (q.netns, q.sk_cookie, q.local_port, q.remote_port),
        _ => return None,
    };
    Some(Endpoint {
        session: fact.session.0,
        netns,
        cookie: cookie.filter(|v| *v != 0)?,
        local: local?,
        remote: remote?,
    })
}

fn otlp(
    operation: &str,
    flow: &ProgramFlow,
    transport: &FlowSnapshot,
    facts: &[FactEnvelope],
) -> bool {
    let (reply, kind) = if operation == "otlp_export_error" {
        ("receive_error_status", RpcFrameKind::OtlpError)
    } else {
        ("receive_partial_rejection", RpcFrameKind::OtlpPartial)
    };
    let mut pending = None;
    let mut outstanding = false;
    for &id in &transport.evidence.packet_facts {
        let Some(fact) = lookup(facts, id) else {
            return false;
        };
        let FactKind::PacketMeta(p) = &fact.kind else {
            return false;
        };
        let pos = flow.stages.partition_point(|stage| stage.at < id);
        let phase = flow
            .stages
            .get(pos)
            .filter(|s| s.at == id)
            .and_then(|s| s.phase.as_deref());
        if p.dir == PacketDir::Egress {
            // No stream reassembly: never pair across another sampled request or a pipeline.
            if outstanding {
                return false;
            }
            outstanding = true;
            if phase == Some("send_export") {
                let Some(signal) = OtlpSignal::request(p) else {
                    return false;
                };
                let Some(peer) = endpoint(fact) else {
                    return false;
                };
                pending = Some((peer, signal, fact.ts));
            }
            continue;
        }
        outstanding = false;
        if let Some((peer, signal, ts)) = pending.take()
            && phase == Some(reply)
            && endpoint(fact) == Some(peer)
            && ts <= fact.ts
            && kind
                .parse(&fact.kind)
                .is_some_and(|f| f.signal.is_none_or(|s| s == signal))
        {
            return true;
        }
    }
    false
}

struct Stream {
    last: SystemTime,
    sent: usize,
    received: usize,
    replied: bool,
}

fn streams(operation: &str, flow: &ProgramFlow, facts: &[FactEnvelope]) -> bool {
    use RpcFrameKind::*;
    let mut streams = BTreeMap::<(Endpoint, u64), Stream>::new();
    for stage in &flow.stages {
        let Some(phase) = stage.phase.as_deref() else {
            continue;
        };
        let kind = match phase {
            "send_headers" => GrpcRequest,
            "send_message" => GrpcSend,
            "receive_message" => GrpcReceive,
            "receive_status" => GrpcStatus,
            "send_request_stream" => Http3SendRequest,
            "receive_request_stream" => Http3ReceiveRequest,
            "send_response_stream" => Http3SendResponse,
            "receive_response_stream" => Http3ReceiveResponse,
            "receive_close" | "send_close" => {
                if !matches!(
                    operation,
                    "http3_close"
                        | "http3_close_observation"
                        | "http3_server_close"
                        | "http3_server_close_observation"
                ) {
                    return false;
                }
                let Some(fact) = lookup(facts, stage.at) else {
                    return false;
                };
                let peer = endpoint(fact);
                return streams.iter().any(|((key, _), s)| {
                    Some(*key) == peer
                        && s.last <= fact.ts
                        && (phase == "receive_close" || s.replied)
                });
            }
            _ => continue,
        };
        let Some(fact) = lookup(facts, stage.at) else {
            return false;
        };
        let Some(peer) = endpoint(fact) else {
            return false;
        };
        let Some(frame) = kind.parse(&fact.kind) else {
            return false;
        };
        let key = (peer, frame.stream);
        if matches!(kind, GrpcRequest | Http3SendRequest | Http3ReceiveRequest) {
            if streams.len() == 64 || streams.contains_key(&key) {
                return false;
            }
            streams.insert(
                key,
                Stream {
                    last: fact.ts,
                    sent: 0,
                    received: 0,
                    replied: false,
                },
            );
            continue;
        }
        let Some(stream) = streams.get_mut(&key) else {
            continue;
        };
        if stream.last > fact.ts {
            return false;
        }
        stream.last = fact.ts;
        match kind {
            GrpcSend => stream.sent += frame.messages,
            GrpcReceive if stream.sent > 0 => stream.received += frame.messages,
            GrpcStatus => return operation == "grpc_status",
            Http3SendResponse | Http3ReceiveResponse => {
                stream.replied = true;
                if matches!(
                    operation,
                    "http3_request" | "http3_server_response" | "http3_server"
                ) {
                    return true;
                }
            }
            _ => (),
        }
    }
    streams.values().any(|s| match operation {
        "grpc_call" => s.sent == 1 && s.received == 1,
        "grpc_stream" => s.sent > 0 && s.received > 0 && (s.sent > 1 || s.received > 1),
        _ => false,
    })
}
