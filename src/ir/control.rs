//! Link and ICMP candidates. Offsets start at the ARP or ICMP header,
//! not the Ethernet or IP header. Missing bytes are not implicit zeroes.
use super::packet_bytes::read_header;
use crate::ledger::{PacketDir, PacketMetaFact};

const MAX_V4_QUOTE: u16 = 8 + 60 + 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlPacketKind {
    ArpRequest,
    ArpReply,
    IcmpEchoRequest,
    IcmpEchoReply,
    IcmpUnreachable,
    Icmpv6EchoRequest,
    Icmpv6EchoReply,
    Icmpv6Unreachable,
    NdpSolicit,
    NdpAdvertise,
}

impl ControlPacketKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ArpRequest => "arp_request",
            Self::ArpReply => "arp_reply",
            Self::IcmpEchoRequest => "icmp_echo_request",
            Self::IcmpEchoReply => "icmp_echo_reply",
            Self::IcmpUnreachable => "icmp_unreachable",
            Self::Icmpv6EchoRequest => "icmpv6_echo_request",
            Self::Icmpv6EchoReply => "icmpv6_echo_reply",
            Self::Icmpv6Unreachable => "icmpv6_unreachable",
            Self::NdpSolicit => "ndp_solicit",
            Self::NdpAdvertise => "ndp_advertise",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [
            Self::ArpRequest,
            Self::ArpReply,
            Self::IcmpEchoRequest,
            Self::IcmpEchoReply,
            Self::IcmpUnreachable,
            Self::Icmpv6EchoRequest,
            Self::Icmpv6EchoReply,
            Self::Icmpv6Unreachable,
            Self::NdpSolicit,
            Self::NdpAdvertise,
        ]
        .into_iter()
        .find(|kind| kind.label() == label)
    }

    pub(super) fn direction(self) -> PacketDir {
        match self {
            Self::ArpRequest
            | Self::IcmpEchoRequest
            | Self::Icmpv6EchoRequest
            | Self::NdpSolicit => PacketDir::Egress,
            _ => PacketDir::Ingress,
        }
    }

    pub(super) fn sample_len(self) -> u16 {
        match self {
            Self::ArpRequest | Self::ArpReply => 28,
            Self::IcmpUnreachable => MAX_V4_QUOTE,
            Self::Icmpv6Unreachable => 8 + 40,
            Self::NdpSolicit | Self::NdpAdvertise => 24,
            _ => 8,
        }
    }

    pub(super) fn matches(self, p: &PacketMetaFact) -> bool {
        self.matches_header(p, &mut [0; MAX_V4_QUOTE as usize])
    }

    pub(crate) fn echo_key(self, p: &PacketMetaFact) -> Option<[u8; 4]> {
        let mut header = [0; 8];
        self.matches_header(p, &mut header)
            .then(|| [header[4], header[5], header[6], header[7]])
    }

    fn matches_header(self, p: &PacketMetaFact, buf: &mut [u8]) -> bool {
        let (l3, l4, outer) = match self {
            Self::ArpRequest | Self::ArpReply => (0x0806, 0, 0),
            Self::IcmpEchoRequest | Self::IcmpEchoReply | Self::IcmpUnreachable => (0x0800, 1, 20),
            _ => (0x86dd, 58, 40),
        };
        if p.dir != self.direction()
            || (p.l3_proto, p.l4_proto) != (l3, l4)
            || p.local_port.is_some()
            || p.remote_port.is_some()
        {
            return false;
        }
        let mut n = self.sample_len();
        if self == Self::IcmpUnreachable {
            // The quoted IPv4 header may contain options. Only require the
            // quoted header and eight data octets, not the original datagram.
            let Some(first @ 0x45..=0x4f) = p.payload_bytes.get(&8).copied() else {
                return false;
            };
            n = 8 + u16::from(first & 15) * 4 + 8;
        }
        if p.tot_len < outer + u32::from(n) {
            return false;
        }
        let Some(bytes) = buf.get_mut(..usize::from(n)) else {
            return false;
        };
        if !read_header(p, bytes) {
            return false;
        }
        match self {
            Self::ArpRequest | Self::ArpReply => {
                let op = if self == Self::ArpRequest { 1 } else { 2 };
                bytes[..8] == [0, 1, 8, 0, 6, 4, 0, op]
            }
            Self::IcmpEchoRequest => bytes[..2] == [8, 0],
            Self::IcmpEchoReply => bytes[..2] == [0, 0],
            Self::Icmpv6EchoRequest => bytes[..2] == [128, 0],
            Self::Icmpv6EchoReply => bytes[..2] == [129, 0],
            Self::IcmpUnreachable => {
                bytes[0] == 3
                    && bytes[1] <= 15
                    && u16::from_be_bytes([bytes[10], bytes[11]]) >= n - 8
            }
            Self::Icmpv6Unreachable => bytes[0] == 1 && bytes[1] <= 9 && bytes[8] >> 4 == 6,
            Self::NdpSolicit | Self::NdpAdvertise => {
                let ty = if self == Self::NdpSolicit { 135 } else { 136 };
                bytes[..2] == [ty, 0] && bytes[8] != 0xff && bytes[8..24] != [0; 16]
            }
        }
    }
}
