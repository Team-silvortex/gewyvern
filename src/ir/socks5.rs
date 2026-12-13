//! Aligned SOCKS5 headers, one frame per prepared TCP fact. Neither the
//! destination nor the contents of an authentication request are decoded.
use super::{
    ObservationScope,
    packet_bytes::{read_prefix, sample_fits},
};
use crate::ledger::{PacketDir, PacketMetaFact};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Socks5FrameKind {
    OfferNone,
    OfferPassword,
    SelectNone,
    SelectPassword,
    AuthRequest,
    AuthOk,
    AuthDenied,
    ConnectRequest,
    ConnectSuccess,
    ConnectDenied,
}

impl Socks5FrameKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::OfferNone => "offer_none",
            Self::OfferPassword => "offer_password",
            Self::SelectNone => "select_none",
            Self::SelectPassword => "select_password",
            Self::AuthRequest => "auth_request",
            Self::AuthOk => "auth_ok",
            Self::AuthDenied => "auth_denied",
            Self::ConnectRequest => "connect_request",
            Self::ConnectSuccess => "connect_success",
            Self::ConnectDenied => "connect_denied",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        [
            Self::OfferNone,
            Self::OfferPassword,
            Self::SelectNone,
            Self::SelectPassword,
            Self::AuthRequest,
            Self::AuthOk,
            Self::AuthDenied,
            Self::ConnectRequest,
            Self::ConnectSuccess,
            Self::ConnectDenied,
        ]
        .into_iter()
        .find(|kind| kind.label() == label)
    }

    pub(super) fn scope(self) -> ObservationScope {
        let dir = match self {
            Self::OfferNone | Self::OfferPassword | Self::AuthRequest | Self::ConnectRequest => {
                PacketDir::Egress
            }
            _ => PacketDir::Ingress,
        };
        ObservationScope {
            dir: Some(dir),
            local_port: None,
            remote_port: Some(1080),
        }
    }

    pub(super) fn sample_len(self) -> u16 {
        match self {
            Self::OfferNone | Self::OfferPassword => 4,
            Self::ConnectRequest | Self::ConnectSuccess | Self::ConnectDenied => 5,
            _ => 2,
        }
    }

    pub(crate) fn matches(self, p: &PacketMetaFact) -> bool {
        let scope = self.scope();
        if p.l4_proto != 6
            || p.udp_offload.is_some()
            || p.remote_port != scope.remote_port
            || Some(p.dir) != scope.dir
        {
            return false;
        }
        let overhead = match p.l3_proto {
            0x0800 if p.tot_len <= 65535 => 40,
            0x86dd if p.tot_len <= 65575 => 60,
            _ => return false,
        };
        let Some(len) = p.tot_len.checked_sub(overhead) else {
            return false;
        };
        let len = len as usize;
        if !sample_fits(p, len) {
            return false;
        }
        let mut header = [0; 5];
        let bytes = read_prefix(p, &mut header[..len.min(self.sample_len().into())]);
        match self {
            Self::OfferNone | Self::OfferPassword => {
                let method = if self == Self::OfferNone { 0 } else { 2 };
                matches!((len,bytes), (3,[5,1,m]) if *m == method)
                    || matches!((len, bytes), (4, [5, 2, 0, 2] | [5, 2, 2, 0]))
            }
            Self::SelectNone => len == 2 && bytes == [5, 0],
            Self::SelectPassword => len == 2 && bytes == [5, 2],
            Self::AuthRequest => {
                // RFC 1929: only VER, ULEN and the possible total-length
                // range. Never require a sample of either variable field.
                let [1, n @ 1..=255] = bytes else {
                    return false;
                };
                let fixed = 3 + usize::from(*n);
                (fixed + 1..=fixed + 255).contains(&len)
            }
            Self::AuthOk => len == 2 && bytes == [1, 0],
            Self::AuthDenied => len == 2 && matches!(bytes, [1, 1..=255]),
            Self::ConnectRequest => connect(bytes, len, 1),
            Self::ConnectSuccess => connect(bytes, len, 0),
            Self::ConnectDenied => connect(bytes, len, 5),
        }
    }
}

fn connect(bytes: &[u8], len: usize, expected: u8) -> bool {
    let [5, code, 0, address_type, rest @ ..] = bytes else {
        return false;
    };
    *code == expected
        && match address_type {
            1 => len == 10,
            4 => len == 22,
            3 => matches!(rest, [n @ 1..=255] if len == 7 + usize::from(*n)),
            _ => false,
        }
}
