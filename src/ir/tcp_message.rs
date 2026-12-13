//! Client-side aligned TCP headers. No connection establishment or TCP reassembly.
mod https;
mod imap;
mod websocket;

use super::{
    ObservationScope,
    packet_bytes::{read_prefix, sample_fits},
    syslog,
};
use crate::ledger::{FactEnvelope, FactKind, PacketDir, PacketMetaFact};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TcpMessageKind {
    ImapBanner,
    ImapLogin,
    ImapLoginOk,
    ImapLoginNo,
    ImapSelect,
    ImapSelectOk,
    HttpsHello,
    WsUpgrade,
    WsSwitch,
    WsSendText,
    WsReceiveText,
    WsSendBinary,
    WsReceiveBinary,
    WsSendClose,
    WsReceiveClose,
    SyslogTcp,
    SyslogTls,
}

impl TcpMessageKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ImapBanner => "imap_banner",
            Self::ImapLogin => "imap_login",
            Self::ImapLoginOk => "imap_login_ok",
            Self::ImapLoginNo => "imap_login_no",
            Self::ImapSelect => "imap_select",
            Self::ImapSelectOk => "imap_select_ok",
            Self::HttpsHello => "https_hello",
            Self::WsUpgrade => "ws_upgrade",
            Self::WsSwitch => "ws_switch",
            Self::WsSendText => "ws_send_text",
            Self::WsReceiveText => "ws_receive_text",
            Self::WsSendBinary => "ws_send_binary",
            Self::WsReceiveBinary => "ws_receive_binary",
            Self::WsSendClose => "ws_send_close",
            Self::WsReceiveClose => "ws_receive_close",
            Self::SyslogTcp => "syslog_tcp",
            Self::SyslogTls => "syslog_tls",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [
            Self::ImapBanner,
            Self::ImapLogin,
            Self::ImapLoginOk,
            Self::ImapLoginNo,
            Self::ImapSelect,
            Self::ImapSelectOk,
            Self::HttpsHello,
            Self::WsUpgrade,
            Self::WsSwitch,
            Self::WsSendText,
            Self::WsReceiveText,
            Self::WsSendBinary,
            Self::WsReceiveBinary,
            Self::WsSendClose,
            Self::WsReceiveClose,
            Self::SyslogTcp,
            Self::SyslogTls,
        ]
        .into_iter()
        .find(|kind| kind.label() == label)
    }

    pub(super) fn scope(self) -> ObservationScope {
        use PacketDir::*;
        let (dir, port) = match self {
            Self::HttpsHello => (Egress, 443),
            Self::WsUpgrade | Self::WsSendText | Self::WsSendBinary | Self::WsSendClose => {
                (Egress, 80)
            }
            Self::WsSwitch | Self::WsReceiveText | Self::WsReceiveBinary | Self::WsReceiveClose => {
                (Ingress, 80)
            }
            Self::SyslogTcp => (Egress, 514),
            Self::SyslogTls => (Egress, 6514),
            Self::ImapLogin | Self::ImapSelect => (Egress, 143),
            _ => (Ingress, 143),
        };
        ObservationScope {
            dir: Some(dir),
            remote_port: Some(port),
            local_port: None,
        }
    }

    pub(super) fn sample_len(self) -> u16 {
        match self {
            Self::HttpsHello | Self::WsUpgrade | Self::WsSwitch => 512,
            Self::WsSendText
            | Self::WsReceiveText
            | Self::WsSendBinary
            | Self::WsReceiveBinary
            | Self::WsSendClose
            | Self::WsReceiveClose => 8,
            Self::SyslogTcp => syslog::MAX_SAMPLE as u16,
            Self::SyslogTls => 11,
            _ => imap::MAX_PREFIX as u16,
        }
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
            _ => imap::matches(self, fact, p, len, facts),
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
