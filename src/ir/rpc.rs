//! Bounded, aligned evidence from a single packet or already-decoded QUIC fact.
use super::ObservationScope;
use crate::ledger::{FactKind, FactKindTag, PacketDir, QuicFrameType};
use std::collections::BTreeMap;

mod grpc;
mod http3;
mod hy2;
mod otlp;
pub(crate) use otlp::OtlpSignal;

pub(crate) const MAX_BYTES: u16 = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RpcFrameKind {
    GrpcRequest,
    GrpcSend,
    GrpcReceive,
    GrpcStatus,
    OtlpPartial,
    OtlpError,
    Http3SendRequest,
    Http3ReceiveRequest,
    Http3SendResponse,
    Http3ReceiveResponse,
    Hy2AuthRequest,
    Hy2AuthResponse,
    Hy2TcpRequest,
    Hy2TcpResponse,
    Hy2UdpSend,
    Hy2UdpReceive,
}

impl RpcFrameKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::GrpcRequest => "grpc_request",
            Self::GrpcSend => "grpc_send",
            Self::GrpcReceive => "grpc_receive",
            Self::GrpcStatus => "grpc_status",
            Self::OtlpPartial => "otlp_partial",
            Self::OtlpError => "otlp_error",
            Self::Http3SendRequest => "http3_send_request",
            Self::Http3ReceiveRequest => "http3_receive_request",
            Self::Http3SendResponse => "http3_send_response",
            Self::Hy2AuthRequest => "hy2_auth_request",
            Self::Hy2AuthResponse => "hy2_auth_response",
            Self::Hy2TcpRequest => "hy2_tcp_request",
            Self::Hy2TcpResponse => "hy2_tcp_response",
            Self::Hy2UdpSend => "hy2_udp_send",
            Self::Hy2UdpReceive => "hy2_udp_receive",
            Self::Http3ReceiveResponse => "http3_receive_response",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "grpc_request" => Some(Self::GrpcRequest),
            "grpc_send" => Some(Self::GrpcSend),
            "grpc_receive" => Some(Self::GrpcReceive),
            "grpc_status" => Some(Self::GrpcStatus),
            "otlp_partial" => Some(Self::OtlpPartial),
            "otlp_error" => Some(Self::OtlpError),
            "http3_send_request" => Some(Self::Http3SendRequest),
            "http3_receive_request" => Some(Self::Http3ReceiveRequest),
            "http3_send_response" => Some(Self::Http3SendResponse),
            "hy2_auth_request" => Some(Self::Hy2AuthRequest),
            "hy2_auth_response" => Some(Self::Hy2AuthResponse),
            "hy2_tcp_request" => Some(Self::Hy2TcpRequest),
            "hy2_tcp_response" => Some(Self::Hy2TcpResponse),
            "hy2_udp_send" => Some(Self::Hy2UdpSend),
            "hy2_udp_receive" => Some(Self::Hy2UdpReceive),
            "http3_receive_response" => Some(Self::Http3ReceiveResponse),
            _ => None,
        }
    }

    pub(super) fn fact_kind(self) -> FactKindTag {
        use RpcFrameKind::*;
        match self {
            Hy2AuthRequest | Hy2AuthResponse | Hy2TcpRequest | Hy2TcpResponse | Hy2UdpSend
            | Hy2UdpReceive | Http3SendRequest | Http3ReceiveRequest | Http3SendResponse
            | Http3ReceiveResponse => FactKindTag::QuicMeta,
            _ => FactKindTag::PacketMeta,
        }
    }

    pub(super) fn scope(self, port: u16) -> ObservationScope {
        use RpcFrameKind::*;
        let local = matches!(self, Http3ReceiveRequest | Http3SendResponse);
        let dir = match self {
            Hy2AuthRequest | Hy2TcpRequest | Hy2UdpSend | GrpcRequest | GrpcSend
            | Http3SendRequest | Http3SendResponse => PacketDir::Egress,
            _ => PacketDir::Ingress,
        };
        ObservationScope {
            dir: Some(dir),
            local_port: local.then_some(port),
            remote_port: (!local).then_some(port),
        }
    }

    pub(super) fn matches(self, port: u16, fact: &FactKind) -> bool {
        let scope = self.scope(port);
        let (dir, local, remote) = match fact {
            FactKind::PacketMeta(p) => (p.dir, p.local_port, p.remote_port),
            FactKind::QuicMeta(q) => (q.dir, q.local_port, q.remote_port),
            _ => return false,
        };
        Some(dir) == scope.dir
            && scope.local_port.is_none_or(|p| local == Some(p))
            && scope.remote_port.is_none_or(|p| remote == Some(p))
            && self.parse(fact).is_some()
    }

    pub(crate) fn parse(self, fact: &FactKind) -> Option<Frame> {
        use RpcFrameKind::*;
        let payload = match (self.fact_kind(), fact) {
            (FactKindTag::PacketMeta, FactKind::PacketMeta(p)) if p.l4_proto == 6 => {
                &p.payload_bytes
            }
            (FactKindTag::QuicMeta, FactKind::QuicMeta(q))
                if !q.long_header
                    && q.packet_type.is_none()
                    && q.frame_types
                        .contains(&if matches!(self, Hy2UdpSend | Hy2UdpReceive) {
                            QuicFrameType::Datagram
                        } else {
                            QuicFrameType::Stream
                        }) =>
            {
                &q.payload_bytes
            }
            _ => return None,
        };
        let mut buf = [0; MAX_BYTES as usize];
        let bytes = prefix(payload, &mut buf);
        match self {
            GrpcRequest | GrpcSend | GrpcReceive | GrpcStatus => grpc::parse(bytes, self),
            OtlpError | OtlpPartial => otlp::parse(bytes, self),
            Hy2AuthRequest | Hy2AuthResponse | Hy2TcpRequest | Hy2TcpResponse | Hy2UdpSend
            | Hy2UdpReceive => hy2::parse(bytes, self),
            _ => http3::parse(
                bytes,
                matches!(self, Http3SendRequest | Http3ReceiveRequest),
            ),
        }
    }
}

#[derive(Default)]
pub(crate) struct Frame {
    pub stream: u64,
    pub messages: usize,
    pub signal: Option<OtlpSignal>,
    pub udp_enabled: bool,
    pub datagram_session: Option<u32>,
}

pub(crate) fn prefix<'a>(payload: &BTreeMap<u16, u8>, buf: &'a mut [u8]) -> &'a [u8] {
    let mut len = 0;
    for (&offset, &byte) in payload.iter().take(buf.len()) {
        if usize::from(offset) != len {
            break;
        }
        buf[len] = byte;
        len += 1;
    }
    &buf[..len]
}
