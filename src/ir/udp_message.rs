//! Bounded checks of prepared client-side UDP payloads, not live decoders.
mod coap;
mod identity;
mod sip;
mod ssdp;
mod tftp;

use super::{
    ObservationScope,
    packet_bytes::{read_prefix, sample_fits},
};
use crate::ledger::{PacketDir, PacketMetaFact};

pub(crate) const MAX_SAMPLE: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UdpMessageKind {
    CoapGet,
    CoapPost,
    CoapPut,
    CoapDelete,
    SsdpDiscovery,
    SsdpNotify,
    TftpRead,
    TftpWrite,
    TftpError,
    SipRegister,
    SipInvite,
    SipBye,
    SipResponse,
    #[serde(rename = "sip_4xx")]
    Sip4xx,
    #[serde(rename = "sip_5xx")]
    Sip5xx,
    #[serde(rename = "sip_6xx")]
    Sip6xx,
    KerberosAs,
    KerberosTgs,
    KerberosAsError,
    RadiusAccess,
    RadiusDenied,
    RadiusChallenge,
    SyslogUdp,
}

pub(crate) enum UdpObservation<'a> {
    Coap {
        message_id: u16,
        token: &'a [u8],
    },
    Sip {
        branch: &'a str,
        call_id: &'a str,
        number: u32,
    },
    Ssdp(&'a [u8]),
    Identity(identity::Observation),
    Plain,
}

impl UdpMessageKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::CoapGet => "coap_get",
            Self::CoapPost => "coap_post",
            Self::CoapPut => "coap_put",
            Self::CoapDelete => "coap_delete",
            Self::SsdpDiscovery => "ssdp_discovery",
            Self::SsdpNotify => "ssdp_notify",
            Self::TftpRead => "tftp_read",
            Self::TftpWrite => "tftp_write",
            Self::TftpError => "tftp_error",
            Self::SipRegister => "sip_register",
            Self::SipInvite => "sip_invite",
            Self::SipBye => "sip_bye",
            Self::SipResponse => "sip_response",
            Self::Sip4xx => "sip_4xx",
            Self::Sip5xx => "sip_5xx",
            Self::Sip6xx => "sip_6xx",
            Self::KerberosAs => "kerberos_as",
            Self::KerberosTgs => "kerberos_tgs",
            Self::KerberosAsError => "kerberos_as_error",
            Self::RadiusAccess => "radius_access",
            Self::RadiusDenied => "radius_denied",
            Self::RadiusChallenge => "radius_challenge",
            Self::SyslogUdp => "syslog_udp",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [
            Self::CoapGet,
            Self::CoapPost,
            Self::CoapPut,
            Self::CoapDelete,
            Self::SsdpDiscovery,
            Self::SsdpNotify,
            Self::TftpRead,
            Self::TftpWrite,
            Self::TftpError,
            Self::SipRegister,
            Self::SipInvite,
            Self::SipBye,
            Self::SipResponse,
            Self::Sip4xx,
            Self::Sip5xx,
            Self::Sip6xx,
            Self::KerberosAs,
            Self::KerberosTgs,
            Self::KerberosAsError,
            Self::RadiusAccess,
            Self::RadiusDenied,
            Self::RadiusChallenge,
            Self::SyslogUdp,
        ]
        .into_iter()
        .find(|k| k.label() == label)
    }

    pub(super) fn scope(self, dir: PacketDir) -> ObservationScope {
        let remote_port = match self {
            Self::CoapGet | Self::CoapPost | Self::CoapPut | Self::CoapDelete => Some(5683),
            Self::SsdpDiscovery | Self::SsdpNotify => Some(1900),
            Self::SipRegister
            | Self::SipInvite
            | Self::SipBye
            | Self::SipResponse
            | Self::Sip4xx
            | Self::Sip5xx
            | Self::Sip6xx => Some(5060),
            Self::KerberosAs | Self::KerberosTgs | Self::KerberosAsError => Some(88),
            Self::RadiusAccess | Self::RadiusDenied | Self::RadiusChallenge => Some(1812),
            Self::SyslogUdp => Some(514),
            // RFC 1350: only the initial request goes to the well-known port.
            Self::TftpRead | Self::TftpWrite | Self::TftpError => {
                (dir == PacketDir::Egress).then_some(69)
            }
        };
        ObservationScope {
            dir: Some(dir),
            local_port: None,
            remote_port,
        }
    }

    pub(super) fn sample_len(self) -> u16 {
        match self {
            Self::KerberosAs
            | Self::KerberosTgs
            | Self::KerberosAsError
            | Self::RadiusAccess
            | Self::RadiusDenied
            | Self::RadiusChallenge
            | Self::SsdpDiscovery
            | Self::SsdpNotify
            | Self::SipRegister
            | Self::SipInvite
            | Self::SipBye
            | Self::SipResponse
            | Self::Sip4xx
            | Self::Sip5xx
            | Self::Sip6xx => MAX_SAMPLE as u16,
            Self::SyslogUdp => super::syslog::MAX_SAMPLE as u16,
            _ => 128,
        }
    }

    pub(super) fn matches(self, dir: PacketDir, p: &PacketMetaFact) -> bool {
        match self.inspect(dir, p, &mut [0; MAX_SAMPLE]) {
            Some(UdpObservation::Identity(header)) => header.selected,
            other => other.is_some(),
        }
    }

    pub(crate) fn is_coap(self) -> bool {
        matches!(
            self,
            Self::CoapGet | Self::CoapPost | Self::CoapPut | Self::CoapDelete
        )
    }

    pub(crate) fn coap_message_id(self, packet: &PacketMetaFact) -> Option<u16> {
        let UdpObservation::Coap { message_id, .. } =
            self.inspect(packet.dir, packet, &mut [0; MAX_SAMPLE])?
        else {
            return None;
        };
        Some(message_id)
    }

    pub(super) fn sample<'a>(
        self,
        dir: PacketDir,
        p: &PacketMetaFact,
        buf: &'a mut [u8],
    ) -> Option<(&'a [u8], usize)> {
        if p.dir != dir
            || p.l4_proto != 17
            || p.local_port? == 0
            || p.remote_port? == 0
            || self
                .scope(dir)
                .remote_port
                .is_some_and(|port| Some(port) != p.remote_port)
        {
            return None;
        }
        let ip = match p.l3_proto {
            0x0800 if p.tot_len <= 65535 => 20,
            0x86dd if p.tot_len <= 65575 => 40,
            _ => return None,
        };
        let ip = match p.udp_offload {
            Some(segment) if segment.matches_packet(p) => u32::from(segment.ip_header_len),
            Some(_) => return None,
            None => ip,
        };
        let len = p.tot_len.checked_sub(ip + 8)? as usize;
        if !sample_fits(p, len) {
            return None;
        }
        let bytes = read_prefix(p, buf.get_mut(..len.min(self.sample_len().into()))?);
        Some((bytes, len))
    }

    // Return only the part needed for correlation. No URI, filename, error
    // text or transfer payload participates in the key.
    pub(crate) fn inspect<'a>(
        self,
        dir: PacketDir,
        p: &PacketMetaFact,
        buf: &'a mut [u8; MAX_SAMPLE],
    ) -> Option<UdpObservation<'a>> {
        let (bytes, len) = self.sample(dir, p, buf)?;
        match self {
            Self::KerberosAs
            | Self::KerberosTgs
            | Self::KerberosAsError
            | Self::RadiusAccess
            | Self::RadiusDenied
            | Self::RadiusChallenge => {
                identity::parse(self, dir, bytes, len).map(UdpObservation::Identity)
            }
            Self::SipRegister
            | Self::SipInvite
            | Self::SipBye
            | Self::SipResponse
            | Self::Sip4xx
            | Self::Sip5xx
            | Self::Sip6xx => sip::parse(self, dir, bytes, len),
            Self::SyslogUdp => (dir == PacketDir::Egress && super::syslog::message(bytes, len))
                .then_some(UdpObservation::Plain),
            Self::CoapGet => coap::parse(dir, bytes, len, 1, 0x45),
            Self::CoapPost => coap::parse(dir, bytes, len, 2, 0x41),
            Self::CoapPut => coap::parse(dir, bytes, len, 3, 0x44),
            Self::CoapDelete => coap::parse(dir, bytes, len, 4, 0x42),
            Self::SsdpDiscovery | Self::SsdpNotify if bytes.len() == len => {
                ssdp::target(self, dir, p.l3_proto == 0x86dd, bytes).map(UdpObservation::Ssdp)
            }
            Self::SsdpDiscovery | Self::SsdpNotify => None,
            Self::TftpRead | Self::TftpWrite | Self::TftpError => {
                tftp::matches(self, dir, bytes, len).then_some(UdpObservation::Plain)
            }
        }
    }
}
