//! Header evidence only. The sample starts at a native IP payload or the UDP/TCP payload.
//! No tunnel state, option semantics or inner application data is inferred.
mod gtpu;
mod ipsec;
mod l2tp;
mod pptp;
mod wireguard;

use super::{
    ObservationScope,
    packet_bytes::{read_prefix, sample_fits},
};
use crate::ledger::{PacketDir, PacketMetaFact};

const IPV4: u16 = 0x0800;
const IPV6: u16 = 0x86dd;
const ETHERNET: u16 = 0x6558;
const MAX_IPV4_HEADER: u16 = 60;
const MAX_GENEVE: u16 = 8 + 63 * 4 + MAX_IPV4_HEADER;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelPacketKind {
    GreEncap,
    GreKeepalive,
    Vxlan,
    GeneveEncap,
    GeneveOptions,
    GtpuEcho,
    L2tpControl,
    L2tpSession,
    PptpControl,
    PptpData,
    IpsecEsp,
    IpsecAh,
    WireguardHandshake,
    WireguardCookie,
    WireguardTransport,
}

impl TunnelPacketKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::GreEncap => "gre_encap",
            Self::GreKeepalive => "gre_keepalive",
            Self::Vxlan => "vxlan",
            Self::GeneveEncap => "geneve_encap",
            Self::GeneveOptions => "geneve_options",
            Self::GtpuEcho => "gtpu_echo",
            Self::L2tpControl => "l2tp_control",
            Self::L2tpSession => "l2tp_session",
            Self::PptpControl => "pptp_control",
            Self::PptpData => "pptp_data",
            Self::IpsecEsp => "ipsec_esp",
            Self::IpsecAh => "ipsec_ah",
            Self::WireguardHandshake => "wireguard_handshake",
            Self::WireguardCookie => "wireguard_cookie",
            Self::WireguardTransport => "wireguard_transport",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [
            Self::GreEncap,
            Self::GreKeepalive,
            Self::Vxlan,
            Self::GeneveEncap,
            Self::GeneveOptions,
            Self::GtpuEcho,
            Self::L2tpControl,
            Self::L2tpSession,
            Self::PptpControl,
            Self::PptpData,
            Self::IpsecEsp,
            Self::IpsecAh,
            Self::WireguardHandshake,
            Self::WireguardCookie,
            Self::WireguardTransport,
        ]
        .into_iter()
        .find(|kind| kind.label() == label)
    }

    pub(super) fn scope(self, dir: PacketDir) -> ObservationScope {
        let destination = |port| match dir {
            PacketDir::Egress => (None, Some(port)),
            PacketDir::Ingress => (Some(port), None),
        };
        let (local_port, remote_port) = match self {
            Self::Vxlan => destination(4789),
            Self::GeneveEncap | Self::GeneveOptions => destination(6081),
            Self::GtpuEcho => (None, Some(2152)),
            Self::WireguardHandshake | Self::WireguardCookie | Self::WireguardTransport => {
                (None, Some(51820))
            }
            // L2TP and PPTP control can have the service port on either side.
            _ => (None, None),
        };
        ObservationScope {
            dir: Some(dir),
            local_port,
            remote_port,
        }
    }

    pub(super) const fn sample_len(self) -> u16 {
        match self {
            Self::GreEncap => 16 + MAX_IPV4_HEADER,
            Self::GreKeepalive => 4 + 20 + 4,
            Self::Vxlan => 8 + 14,
            Self::GeneveEncap | Self::GeneveOptions => MAX_GENEVE,
            Self::GtpuEcho => 128,
            Self::L2tpControl => 256,
            Self::L2tpSession => 64,
            Self::PptpControl => 12,
            Self::PptpData => 20,
            Self::IpsecEsp => 8,
            Self::IpsecAh => 12,
            Self::WireguardHandshake => 12,
            Self::WireguardCookie => 8,
            Self::WireguardTransport => 16,
        }
    }

    fn payload_len(self, dir: PacketDir, p: &PacketMetaFact) -> Option<usize> {
        let scope = self.scope(dir);
        if p.dir != dir
            || scope.local_port.is_some() && p.local_port != scope.local_port
            || scope.remote_port.is_some() && p.remote_port != scope.remote_port
        {
            return None;
        }
        if matches!(
            self,
            Self::GtpuEcho
                | Self::WireguardHandshake
                | Self::WireguardCookie
                | Self::WireguardTransport
        ) && matches!(p.local_port, None | Some(0))
        {
            return None;
        }
        let outer = match p.l3_proto {
            IPV4 if p.tot_len <= 65535 => 20,
            IPV6 if p.tot_len <= 65535 + 40 => 40,
            _ => return None,
        };
        let has_port = |port| p.local_port == Some(port) || p.remote_port == Some(port);
        let overhead = match self {
            Self::GreEncap
            | Self::GreKeepalive
            | Self::PptpData
            | Self::IpsecEsp
            | Self::IpsecAh => {
                let protocol = match self {
                    Self::IpsecEsp => 50,
                    Self::IpsecAh => 51,
                    _ => 47,
                };
                if p.l4_proto != protocol
                    || p.local_port.is_some()
                    || p.remote_port.is_some()
                    || p.udp_offload.is_some()
                {
                    return None;
                }
                outer
            }
            Self::PptpControl => {
                if p.l4_proto != 6 || !has_port(1723) || p.udp_offload.is_some() {
                    return None;
                }
                outer + 20
            }
            _ => {
                if p.l4_proto != 17
                    || matches!(self, Self::L2tpControl | Self::L2tpSession) && !has_port(1701)
                {
                    return None;
                }
                match p.udp_offload {
                    Some(segment) if segment.matches_packet(p) => {
                        u32::from(segment.ip_header_len) + 8
                    }
                    Some(_) => return None,
                    None => outer + 8,
                }
            }
        };
        let len = p.tot_len.checked_sub(overhead)? as usize;
        sample_fits(p, len).then_some(len)
    }

    fn sample<'a>(
        self,
        dir: PacketDir,
        p: &PacketMetaFact,
        buf: &'a mut [u8],
    ) -> Option<(&'a [u8], usize)> {
        let len = self.payload_len(dir, p)?;
        let prefix = buf.get_mut(..len.min(self.sample_len().into()))?;
        Some((read_prefix(p, prefix), len))
    }

    pub(crate) fn exchange_id(self, dir: PacketDir, p: &PacketMetaFact) -> Option<u32> {
        let mut buf = [0; Self::GtpuEcho.sample_len() as usize];
        let (bytes, len) = self.sample(dir, p, &mut buf)?;
        self.exchange_header(dir, bytes, len)
    }

    fn exchange_header(self, dir: PacketDir, bytes: &[u8], len: usize) -> Option<u32> {
        match self {
            Self::GtpuEcho => gtpu::sequence(dir, bytes, len).map(u32::from),
            Self::WireguardHandshake => wireguard::index(dir, false, bytes, len),
            Self::WireguardCookie => wireguard::index(dir, true, bytes, len),
            _ => None,
        }
    }

    pub(super) fn matches(self, dir: PacketDir, p: &PacketMetaFact) -> bool {
        let mut buf = [0; MAX_GENEVE as usize];
        let Some((bytes, len)) = self.sample(dir, p, &mut buf) else {
            return false;
        };
        match self {
            Self::GtpuEcho | Self::WireguardHandshake | Self::WireguardCookie => {
                self.exchange_header(dir, bytes, len).is_some()
            }
            Self::WireguardTransport => wireguard::transport(bytes, len),
            Self::IpsecEsp => ipsec::esp(bytes, len),
            Self::IpsecAh => ipsec::ah(bytes, len, p.l3_proto == IPV6),
            Self::L2tpControl => l2tp::control(bytes, len),
            Self::L2tpSession => l2tp::session(bytes, len),
            Self::PptpControl => pptp::control(bytes, len),
            Self::PptpData => pptp::data(bytes, len),
            Self::GreEncap => gre(bytes, len),
            Self::GreKeepalive => keepalive(bytes, len),
            Self::Vxlan => {
                bytes.len() >= 8
                    && bytes[..4] == [8, 0, 0, 0]
                    && bytes[7] == 0
                    && inner(ETHERNET, &bytes[8..], len - 8)
            }
            Self::GeneveEncap | Self::GeneveOptions => {
                geneve(bytes, len, self == Self::GeneveOptions)
            }
        }
    }
}

// PPP protocol field: optional address/control, then an odd protocol
// number with or without the leading octet (RFC 1661, sections 2 and 6.5).
fn ppp(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(&[0xff, 3]).unwrap_or(bytes);
    match bytes {
        [0xff, ..] | [] => false,
        [first, ..] if first & 1 != 0 => true,
        [_, second, ..] => second & 1 != 0,
        _ => false,
    }
}

// Require the complete leading inner header, not the entire encapsulated payload.
fn inner(protocol: u16, bytes: &[u8], len: usize) -> bool {
    match protocol {
        ETHERNET => bytes.len() >= 14 && u16::from_be_bytes([bytes[12], bytes[13]]) >= 0x0600,
        IPV4 => {
            let Some(first @ 0x45..=0x4f) = bytes.first().copied() else {
                return false;
            };
            bytes.len() >= usize::from(first & 15) * 4
                && usize::from(u16::from_be_bytes([bytes[2], bytes[3]])) == len
        }
        IPV6 => {
            bytes.len() >= 40
                && bytes[0] >> 4 == 6
                && usize::from(u16::from_be_bytes([bytes[4], bytes[5]])) + 40 == len
        }
        _ => false,
    }
}

fn gre(bytes: &[u8], len: usize) -> bool {
    // GREv0 base header plus checksum/reserved, key and sequence words.
    if bytes.len() < 4 || bytes[0] & !0xb0 != 0 || bytes[1] != 0 {
        return false;
    }
    let offset = 4 + 4 * bytes[0].count_ones() as usize;
    if bytes.len() < offset || (bytes[0] & 0x80 != 0 && bytes[6..8] != [0, 0]) {
        return false;
    }
    inner(
        u16::from_be_bytes([bytes[2], bytes[3]]),
        &bytes[offset..],
        len - offset,
    )
}

fn keepalive(bytes: &[u8], len: usize) -> bool {
    // The reflected form is just a PT-zero GRE header. The outbound form
    // wraps that same empty message in a reverse IPv4/GRE datagram.
    if len == 4 {
        return bytes == [0; 4];
    }
    len == 28
        && bytes.len() == 28
        && bytes[..4] == [0, 0, 8, 0]
        && bytes[4] == 0x45
        && bytes[6..8] == [0, 24]
        && bytes[13] == 47
        && bytes[10] & 0xbf == 0
        && bytes[11] == 0
        && bytes[24..] == [0; 4]
}

fn geneve(bytes: &[u8], len: usize, require_options: bool) -> bool {
    // Version zero data packets only. Both lengths are four-byte units,
    // but an individual option's length excludes its own four-byte header.
    if bytes.len() < 8 || bytes[0] >> 6 != 0 || bytes[1] & !0x40 != 0 || bytes[7] != 0 {
        return false;
    }
    let end = 8 + 4 * usize::from(bytes[0]);
    if end > bytes.len() || (require_options && end == 8) {
        return false;
    }
    let mut options = &bytes[8..end];
    let mut critical = false;
    while !options.is_empty() {
        let [_, _, ty, size, data @ ..] = options else {
            return false;
        };
        if *size > 31 {
            return false;
        }
        let Some(rest) = data.get(4 * usize::from(*size)..) else {
            return false;
        };
        critical |= ty & 0x80 != 0;
        options = rest;
    }
    critical == (bytes[1] & 0x40 != 0)
        && inner(
            u16::from_be_bytes([bytes[2], bytes[3]]),
            &bytes[end..],
            len - end,
        )
}
