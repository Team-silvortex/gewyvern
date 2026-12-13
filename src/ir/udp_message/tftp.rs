use super::{PacketDir, UdpMessageKind};

pub(super) fn matches(kind: UdpMessageKind, dir: PacketDir, bytes: &[u8], len: usize) -> bool {
    use UdpMessageKind::*;
    match (dir, kind, bytes) {
        (PacketDir::Egress, TftpRead | TftpError, [0, 1, body @ ..])
        | (PacketDir::Egress, TftpWrite, [0, 2, body @ ..]) => len == bytes.len() && request(body),
        // Only the first DATA/ACK is in scope. Zero bytes can finish a read.
        (PacketDir::Ingress, TftpRead, [0, 3, 0, 1, ..]) => (4..=516).contains(&len),
        (PacketDir::Ingress, TftpWrite, [0, 4, 0, 0]) => len == 4,
        (PacketDir::Ingress, TftpError, [0, 5, 0, 0..=7, text @ .., 0]) => {
            len == bytes.len() && !text.contains(&0)
        }
        _ => false,
    }
}

fn request(body: &[u8]) -> bool {
    let Some(fields) = body.strip_suffix(&[0]) else {
        return false;
    };
    let mut parts = fields.split(|&b| b == 0);
    let (Some(name), Some(mode), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !name.is_empty()
        && (mode.eq_ignore_ascii_case(b"octet") || mode.eq_ignore_ascii_case(b"netascii"))
}
