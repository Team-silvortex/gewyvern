use super::{PacketDir, PacketMetaFact, TcpMessageKind, payload_len, read_prefix};

impl TcpMessageKind {
    // The second field is the client's X.224 reference or the MCS channel ID.
    pub(crate) fn rdp_record(p: &PacketMetaFact) -> Option<(Self, u16)> {
        let len = payload_len(p)?;
        let mut buf = [0; 19];
        let b = read_prefix(p, &mut buf[..len.min(19)]);
        if b.len() < 11 || b[..2] != [3, 0] || usize::from(u16::from_be_bytes([b[2], b[3]])) != len
        {
            return None;
        }
        if b[4..7] == [2, 0xf0, 0x80] {
            return channel(b, len, p.dir);
        }
        // Fixed X.224 header, optionally one 8-byte negotiation structure.
        // Cookies, routing tokens and correlation information are out of scope.
        if b.len() != len || usize::from(b[4]) + 5 != len {
            return None;
        }
        let negotiation = match &b[11..] {
            [] => None,
            [kind, _, 8, 0, _, _, _, _] => Some(*kind),
            _ => return None,
        };
        let dest = u16::from_be_bytes([b[6], b[7]]);
        let src = u16::from_be_bytes([b[8], b[9]]);
        match (p.dir, b[5], b[10], negotiation) {
            (PacketDir::Egress, 0xe0, 0, None | Some(1)) if dest == 0 => {
                Some((Self::RdpRequest, src))
            }
            (PacketDir::Ingress, 0xd0, 0, None | Some(2)) => Some((Self::RdpConfirm, dest)),
            (PacketDir::Ingress, 0xd0, 0, Some(3)) => Some((Self::RdpFailure, dest)),
            (PacketDir::Ingress, 0x80, _, None) => Some((Self::RdpDisconnect, dest)),
            _ => None,
        }
    }
}

fn channel(b: &[u8], len: usize, dir: PacketDir) -> Option<(TcpMessageKind, u16)> {
    let kind = match (dir, b[7]) {
        (PacketDir::Egress, 0x64) => TcpMessageKind::RdpSendChannel,
        (PacketDir::Ingress, 0x68) => TcpMessageKind::RdpReceiveChannel,
        _ => return None,
    };
    let id = u16::from_be_bytes([b[10], *b.get(11)?]);
    if id == 0 || *b.get(12)? != 0x70 {
        return None;
    }
    let (header, data) = match *b.get(13)? {
        n @ 1..=127 => (14, usize::from(n)),
        n @ 0x80..=0xbf => (15, usize::from(u16::from_be_bytes([n & 0x3f, *b.get(14)?]))),
        _ => return None,
    };
    (header + data == len && (header == 14 || data >= 128)).then_some((kind, id))
}
