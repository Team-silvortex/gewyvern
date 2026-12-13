//! Synthetic headers only. No real session, share or object data.
pub fn x224(code: u8, negotiation: Option<u8>) -> Vec<u8> {
    let len = if negotiation.is_some() { 19 } else { 11 };
    let mut b = vec![3, 0, 0, len, len - 5, code, 0, 0, 0, 0, 0];
    if let Some(kind) = negotiation {
        b.extend([kind, 0, 8, 0, 1, 0, 0, 0]);
    }
    b
}

pub fn channel(tag: u8, id: u16) -> Vec<u8> {
    let [high, low] = id.to_be_bytes();
    vec![3, 0, 0, 15, 2, 0xf0, 0x80, tag, 0, 1, high, low, 0x70, 1, 0]
}

pub fn smb(command: u16, reply: bool, message: u64) -> Vec<u8> {
    let size: u16 = match (command, reply) {
        (0, false) => 36,
        (0, true) => 65,
        (1, false) => 25,
        (1, true) | (3, false) => 9,
        (3, true) => 16,
        _ => unreachable!(),
    };
    let wire = 64 + u32::from(size & !1) + 2;
    let mut b = vec![0u8; 4 + wire as usize];
    b[..4].copy_from_slice(&wire.to_be_bytes());
    b[4..10].copy_from_slice(b"\xfeSMB\x40\x00");
    b[16..18].copy_from_slice(&command.to_le_bytes());
    b[20] = u8::from(reply);
    b[28..36].copy_from_slice(&message.to_le_bytes());
    b[68..70].copy_from_slice(&size.to_le_bytes());
    b
}

pub const OBJECT: &[u8] = b"GET /fixture/item HTTP/1.1\r\nHost: s3.amazonaws.com\r\n\r\n";
pub const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
