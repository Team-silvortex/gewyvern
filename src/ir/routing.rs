//! Single-message evidence, not routing state. TCP messages must start at
//! offset zero; IP datagrams use a plain IPv4 header (no IP options).
use super::{ObservationScope, packet_bytes::read_header};
use crate::ledger::{PacketDir, PacketMetaFact};

const OPEN_MAX: u16 = 29 + 255;
const OSPF_MAX: u16 = 512;
const RIP_MAX: u16 = 4 + 25 * 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingPacketKind {
    BgpSendOpen,
    BgpReceiveOpen,
    BgpSendKeepalive,
    BgpReceiveKeepalive,
    OspfSendHello,
    OspfReceiveHello,
    OspfSendDbdesc,
    OspfReceiveDbdesc,
    RipRequest,
    RipResponse,
    RipUnreachable,
}

impl RoutingPacketKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::BgpSendOpen => "bgp_send_open",
            Self::BgpReceiveOpen => "bgp_receive_open",
            Self::BgpSendKeepalive => "bgp_send_keepalive",
            Self::BgpReceiveKeepalive => "bgp_receive_keepalive",
            Self::OspfSendHello => "ospf_send_hello",
            Self::OspfReceiveHello => "ospf_receive_hello",
            Self::OspfSendDbdesc => "ospf_send_dbdesc",
            Self::OspfReceiveDbdesc => "ospf_receive_dbdesc",
            Self::RipRequest => "rip_request",
            Self::RipResponse => "rip_response",
            Self::RipUnreachable => "rip_unreachable",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [
            Self::BgpSendOpen,
            Self::BgpReceiveOpen,
            Self::BgpSendKeepalive,
            Self::BgpReceiveKeepalive,
            Self::OspfSendHello,
            Self::OspfReceiveHello,
            Self::OspfSendDbdesc,
            Self::OspfReceiveDbdesc,
            Self::RipRequest,
            Self::RipResponse,
            Self::RipUnreachable,
        ]
        .into_iter()
        .find(|kind| kind.label() == label)
    }

    pub(super) fn scope(self) -> ObservationScope {
        let dir = match self {
            Self::BgpSendOpen
            | Self::BgpSendKeepalive
            | Self::OspfSendHello
            | Self::OspfSendDbdesc
            | Self::RipRequest => PacketDir::Egress,
            _ => PacketDir::Ingress,
        };
        let remote_port = match self {
            Self::BgpSendOpen
            | Self::BgpReceiveOpen
            | Self::BgpSendKeepalive
            | Self::BgpReceiveKeepalive => Some(179),
            Self::RipRequest | Self::RipResponse | Self::RipUnreachable => Some(520),
            _ => None,
        };
        ObservationScope {
            dir: Some(dir),
            local_port: None,
            remote_port,
        }
    }

    pub(super) fn sample_len(self) -> u16 {
        match self {
            Self::BgpSendOpen | Self::BgpReceiveOpen => OPEN_MAX,
            Self::BgpSendKeepalive | Self::BgpReceiveKeepalive => 19,
            Self::RipRequest | Self::RipResponse | Self::RipUnreachable => RIP_MAX,
            _ => OSPF_MAX,
        }
    }

    pub(super) fn matches(self, p: &PacketMetaFact) -> bool {
        let scope = self.scope();
        if scope.dir != Some(p.dir) || scope.remote_port != p.remote_port {
            return false;
        }
        match self {
            Self::BgpSendOpen | Self::BgpReceiveOpen => bgp(p, true),
            Self::BgpSendKeepalive | Self::BgpReceiveKeepalive => bgp(p, false),
            Self::OspfSendHello | Self::OspfReceiveHello => ospf(p, true),
            Self::OspfSendDbdesc | Self::OspfReceiveDbdesc => ospf(p, false),
            Self::RipRequest | Self::RipResponse | Self::RipUnreachable => rip(p, self),
        }
    }
}

fn bgp(p: &PacketMetaFact, open: bool) -> bool {
    let overhead = match (p.l3_proto, p.l4_proto) {
        (0x0800, 6) => 40,
        (0x86dd, 6) => 60,
        _ => return false,
    };
    let (Some(&hi), Some(&lo)) = (p.payload_bytes.get(&16), p.payload_bytes.get(&17)) else {
        return false;
    };
    let len = u16::from_be_bytes([hi, lo]);
    let expected = if open {
        (29..=OPEN_MAX).contains(&len)
    } else {
        len == 19
    };
    if !expected || p.tot_len < overhead + u32::from(len) {
        return false;
    }
    let mut buf = [0; OPEN_MAX as usize];
    let msg = &mut buf[..usize::from(len)];
    if !read_header(p, msg) || msg[..16] != [0xff; 16] {
        return false;
    }
    if !open {
        return msg[18] == 4;
    }
    if msg[18..20] != [1, 4]
        || matches!(u16::from_be_bytes([msg[22], msg[23]]), 1 | 2)
        || msg[24..28] == [0; 4]
        || usize::from(msg[28]) != msg.len() - 29
    {
        return false;
    }
    // Classic OPEN only. Walk parameter envelopes, not negotiated capabilities.
    let mut params = &msg[29..];
    while !params.is_empty() {
        let [ty, size, rest @ ..] = params else {
            return false;
        };
        if *ty == 255 {
            return false;
        }
        let Some(tail) = rest.get(usize::from(*size)..) else {
            return false;
        };
        params = tail;
    }
    true
}

fn ipv4_body<'a>(p: &PacketMetaFact, overhead: u32, buf: &'a mut [u8]) -> Option<&'a [u8]> {
    if p.l3_proto != 0x0800 {
        return None;
    }
    let len = p.tot_len.checked_sub(overhead)? as usize;
    let bytes = buf.get_mut(..len)?;
    if p.payload_bytes
        .last_key_value()
        .is_some_and(|(&i, _)| usize::from(i) >= len)
    {
        return None;
    }
    read_header(p, bytes).then_some(bytes)
}

fn ospf(p: &PacketMetaFact, hello: bool) -> bool {
    if p.l4_proto != 89 || p.local_port.is_some() {
        return false;
    }
    let mut buf = [0; OSPF_MAX as usize];
    let Some(msg) = ipv4_body(p, 20, &mut buf) else {
        return false;
    };
    if msg.len() < 32
        || msg[0] != 2
        || usize::from(u16::from_be_bytes([msg[2], msg[3]])) != msg.len()
        || msg[4..8] == [0; 4]
        || msg[14..16] != [0, 0]
    {
        return false;
    }
    if hello {
        return msg[1] == 1
            && msg.len() >= 44
            && (msg.len() - 44).is_multiple_of(4)
            && msg[28..30] != [0, 0]
            && msg[32..36] != [0; 4];
    }
    // Initial DD carries no summaries. Subsequent DDs carry only the 20-byte
    // LSA headers, not the LSAs whose lengths those headers advertise.
    let flags = msg[27];
    let (summaries, remainder) = msg[32..].as_chunks::<20>();
    msg[1] == 2
        && flags <= 7
        && (flags & 4 == 0 || (flags == 7 && summaries.is_empty()))
        && remainder.is_empty()
        && summaries
            .iter()
            .all(|lsa| u16::from_be_bytes([lsa[18], lsa[19]]) >= 20)
}

fn rip(p: &PacketMetaFact, kind: RoutingPacketKind) -> bool {
    if p.l4_proto != 17 {
        return false;
    }
    let mut buf = [0; RIP_MAX as usize];
    let Some(msg) = ipv4_body(p, 28, &mut buf) else {
        return false;
    };
    let request = kind == RoutingPacketKind::RipRequest;
    let command = if request { 1 } else { 2 };
    if msg.len() < 24 || msg[..4] != [command, 2, 0, 0] {
        return false;
    }
    let (entries, remainder) = msg[4..].as_chunks::<20>();
    if !remainder.is_empty() {
        return false;
    }
    // AFI zero with metric 16 asks for the whole table; it is not a withdrawal.
    if request && msg[4..6] == [0, 0] {
        return msg.len() == 24 && msg[4..20] == [0; 16] && msg[20..24] == 16u32.to_be_bytes();
    }
    let mut unreachable = false;
    for entry in entries {
        if entry[..2] != [0, 2] {
            return false;
        }
        if !request {
            let metric = u32::from_be_bytes([entry[16], entry[17], entry[18], entry[19]]);
            if !(1..=16).contains(&metric) {
                return false;
            }
            unreachable |= metric == 16;
        }
    }
    kind != RoutingPacketKind::RipUnreachable || unreachable
}
