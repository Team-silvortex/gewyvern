use super::{PacketDir, PacketMetaFact, TcpMessageKind, payload_len, read_prefix};

impl TcpMessageKind {
    // Direct TCP, one synchronous SMB2 header and the fixed body size field.
    // No session blob, share path or security buffer is needed for matching.
    pub(crate) fn smb_record(p: &PacketMetaFact) -> Option<(Self, u64)> {
        let len = payload_len(p)?;
        let mut buf = [0; 70];
        let b = read_prefix(p, &mut buf);
        if b.len() != 70
            || b[0] != 0
            || u32::from_be_bytes(b[..4].try_into().ok()?) as usize + 4 != len
            || &b[4..10] != b"\xfeSMB\x40\x00"
            || b[24..28] != [0; 4]
        {
            return None;
        }
        let reply = p.dir == PacketDir::Ingress;
        if b[20] & 3 != u8::from(reply) || (reply && b[12..16] != [0; 4]) {
            return None;
        }
        let (kind, size) = match (reply, u16::from_le_bytes([b[16], b[17]])) {
            (false, 0) => (Self::SmbSendNegotiate, 36),
            (true, 0) => (Self::SmbReceiveNegotiate, 65),
            (false, 1) => (Self::SmbSendSessionSetup, 25),
            (true, 1) => (Self::SmbReceiveSessionSetup, 9),
            (false, 3) => (Self::SmbSendTreeConnect, 9),
            (true, 3) => (Self::SmbReceiveTreeConnect, 16),
            _ => return None,
        };
        let message = u64::from_le_bytes(b[28..36].try_into().ok()?);
        // Variable-size bodies include one placeholder byte in StructureSize.
        (message != u64::MAX
            && u16::from_le_bytes([b[68], b[69]]) == size
            && len >= 68 + usize::from(size & !1))
        .then_some((kind, message))
    }
}
