use crate::ledger::PacketDir;

// Only the public header is needed. In a response the first index
// belongs to the responder; the second refers to the initiation.
pub(super) fn index(dir: PacketDir, cookie: bool, bytes: &[u8], len: usize) -> Option<u32> {
    let (ty, size, offset) = match (dir, cookie) {
        (PacketDir::Egress, _) => (1, 148, 4),
        (PacketDir::Ingress, false) => (2, 92, 8),
        (PacketDir::Ingress, true) => (3, 64, 4),
    };
    if len != size || bytes.get(..4)? != [ty, 0, 0, 0] {
        return None;
    }
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

pub(super) fn transport(bytes: &[u8], len: usize) -> bool {
    // 16-byte header, aligned ciphertext, 16-byte tag. A keepalive has
    // no inner packet but is still a transport message.
    bytes.len() == 16 && bytes[..4] == [4, 0, 0, 0] && len >= 32 && len.is_multiple_of(16)
}
