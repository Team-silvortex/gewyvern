//! Client-side aligned TCP headers. No connection establishment or TCP reassembly.
mod https;
mod imap;
mod rdp;
mod s3;
mod smb;
mod websocket;

use super::{
    ObservationScope,
    packet_bytes::{read_prefix, sample_fits},
    syslog,
};
use crate::ledger::{FactEnvelope, FactKind, PacketDir, PacketMetaFact};

// Keep predicate names, direction, port and sampling budget in one place.
macro_rules! tcp_messages {
    ($($kind:ident => ($label:literal, $dir:ident, $port:literal, $len:expr)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
        pub enum TcpMessageKind {
            $(#[serde(rename = $label)] $kind,)+
        }

        impl TcpMessageKind {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$kind,)+];

            pub fn label(self) -> &'static str {
                match self { $(Self::$kind => $label,)+ }
            }

            pub fn from_label(label: &str) -> Option<Self> {
                match label { $($label => Some(Self::$kind),)+ _ => None }
            }

            pub(super) fn scope(self) -> ObservationScope {
                let (dir, port) = match self {
                    $(Self::$kind => (PacketDir::$dir, $port),)+
                };
                ObservationScope {
                    dir: Some(dir),
                    remote_port: Some(port),
                    local_port: None,
                }
            }

            pub(super) fn sample_len(self) -> u16 {
                match self { $(Self::$kind => $len,)+ }
            }
        }
    };
}

tcp_messages! {
    ImapBanner => ("imap_banner", Ingress, 143, imap::MAX_PREFIX as u16),
    ImapLogin => ("imap_login", Egress, 143, imap::MAX_PREFIX as u16),
    ImapLoginOk => ("imap_login_ok", Ingress, 143, imap::MAX_PREFIX as u16),
    ImapLoginNo => ("imap_login_no", Ingress, 143, imap::MAX_PREFIX as u16),
    ImapSelect => ("imap_select", Egress, 143, imap::MAX_PREFIX as u16),
    ImapSelectOk => ("imap_select_ok", Ingress, 143, imap::MAX_PREFIX as u16),
    HttpsHello => ("https_hello", Egress, 443, 512),
    WsUpgrade => ("ws_upgrade", Egress, 80, 512),
    WsSwitch => ("ws_switch", Ingress, 80, 512),
    WsSendText => ("ws_send_text", Egress, 80, 8),
    WsReceiveText => ("ws_receive_text", Ingress, 80, 8),
    WsSendBinary => ("ws_send_binary", Egress, 80, 8),
    WsReceiveBinary => ("ws_receive_binary", Ingress, 80, 8),
    WsSendClose => ("ws_send_close", Egress, 80, 8),
    WsReceiveClose => ("ws_receive_close", Ingress, 80, 8),
    SyslogTcp => ("syslog_tcp", Egress, 514, syslog::MAX_SAMPLE as u16),
    SyslogTls => ("syslog_tls", Egress, 6514, 11),
    RdpRequest => ("rdp_request", Egress, 3389, 19),
    RdpConfirm => ("rdp_confirm", Ingress, 3389, 19),
    RdpDisconnect => ("rdp_disconnect", Ingress, 3389, 19),
    RdpFailure => ("rdp_failure", Ingress, 3389, 19),
    RdpSendChannel => ("rdp_send_channel", Egress, 3389, 19),
    RdpReceiveChannel => ("rdp_receive_channel", Ingress, 3389, 19),
    SmbSendNegotiate => ("smb_send_negotiate", Egress, 445, 70),
    SmbReceiveNegotiate => ("smb_receive_negotiate", Ingress, 445, 70),
    SmbSendSessionSetup => ("smb_send_session_setup", Egress, 445, 70),
    SmbReceiveSessionSetup => ("smb_receive_session_setup", Ingress, 445, 70),
    SmbSendTreeConnect => ("smb_send_tree_connect", Egress, 445, 70),
    SmbReceiveTreeConnect => ("smb_receive_tree_connect", Ingress, 445, 70),
    S3ListBuckets => ("s3_list_buckets", Egress, 80, 512),
    S3GetObject => ("s3_get_object", Egress, 80, 512),
    S3HeadObject => ("s3_head_object", Egress, 80, 512),
    S3PutObject => ("s3_put_object", Egress, 80, 512),
    S3DeleteObject => ("s3_delete_object", Egress, 80, 512),
    S3Response => ("s3_response", Ingress, 80, 512),
}

impl TcpMessageKind {
    pub(crate) fn empty_payload(p: &PacketMetaFact) -> bool {
        payload_len(p) == Some(0)
    }

    pub(crate) fn websocket_proof(request: bool, p: &PacketMetaFact) -> Option<[u8; 20]> {
        let mut buf = [0; 512];
        let len = payload_len(p)?;
        let bytes = read_prefix(p, buf.get_mut(..len)?);
        if bytes.len() != len {
            return None;
        }
        websocket::handshake(bytes, request)
    }

    pub(super) fn matches<'a>(
        self,
        fact: &FactEnvelope,
        facts: impl DoubleEndedIterator<Item = &'a FactEnvelope>,
    ) -> bool {
        let FactKind::PacketMeta(p) = &fact.kind else {
            return false;
        };
        let scope = self.scope();
        if Some(p.dir) != scope.dir || p.remote_port != scope.remote_port {
            return false;
        }
        let Some(len) = payload_len(p) else {
            return false;
        };
        match self {
            Self::WsUpgrade | Self::WsSwitch => {
                Self::websocket_proof(self == Self::WsUpgrade, p).is_some()
            }
            Self::HttpsHello => {
                let mut buf = [0; 512];
                let bytes = read_prefix(p, &mut buf[..len.min(512)]);
                bytes.len() == len && https::matches(bytes)
            }
            Self::WsSendText
            | Self::WsReceiveText
            | Self::WsSendBinary
            | Self::WsReceiveBinary
            | Self::WsSendClose
            | Self::WsReceiveClose => websocket::frame(self, read_prefix(p, &mut [0; 8]), len),
            Self::SyslogTcp | Self::SyslogTls => {
                let mut buf = [0; syslog::MAX_SAMPLE];
                let bytes = read_prefix(p, &mut buf[..len.min(self.sample_len().into())]);
                if self == Self::SyslogTcp {
                    syslog::tcp(bytes, len)
                } else {
                    syslog::client_hello(bytes, len)
                }
            }
            Self::RdpRequest
            | Self::RdpConfirm
            | Self::RdpDisconnect
            | Self::RdpFailure
            | Self::RdpSendChannel
            | Self::RdpReceiveChannel => Self::rdp_record(p).is_some_and(|(kind, _)| kind == self),
            Self::SmbSendNegotiate
            | Self::SmbReceiveNegotiate
            | Self::SmbSendSessionSetup
            | Self::SmbReceiveSessionSetup
            | Self::SmbSendTreeConnect
            | Self::SmbReceiveTreeConnect => {
                Self::smb_record(p).is_some_and(|(kind, _)| kind == self)
            }
            Self::S3ListBuckets
            | Self::S3GetObject
            | Self::S3HeadObject
            | Self::S3PutObject
            | Self::S3DeleteObject
            | Self::S3Response => {
                let mut buf = [0; 512];
                let bytes = read_prefix(p, &mut buf[..len.min(512)]);
                s3::classify(bytes, len, p.dir) == Some(self)
            }
            Self::ImapBanner
            | Self::ImapLogin
            | Self::ImapLoginOk
            | Self::ImapLoginNo
            | Self::ImapSelect
            | Self::ImapSelectOk => imap::matches(self, fact, p, len, facts),
        }
    }
}

fn payload_len(p: &PacketMetaFact) -> Option<usize> {
    if p.l4_proto != 6 || p.udp_offload.is_some() || p.local_port? == 0 {
        return None;
    }
    let overhead = match p.l3_proto {
        0x0800 if p.tot_len <= 65535 => 40,
        0x86dd if p.tot_len <= 65575 => 60,
        _ => return None,
    };
    let len = p.tot_len.checked_sub(overhead)? as usize;
    sample_fits(p, len).then_some(len)
}
