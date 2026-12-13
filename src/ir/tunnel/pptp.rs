// RFC 2637 section 2. Fixed sizes include the common 12-byte header.
// A TCP sample may start with one frame followed by other bytes.
pub(super) fn control(bytes: &[u8], len: usize) -> bool {
    const SIZES: [u16; 16] = [
        0, 156, 156, 16, 16, 16, 20, 168, 32, 220, 24, 28, 16, 148, 40, 24,
    ];
    let [hi, lo, 0, 1, 0x1a, 0x2b, 0x3c, 0x4d, 0, ty @ 1..=15, 0, 0] = bytes else {
        return false;
    };
    let size = u16::from_be_bytes([*hi, *lo]);
    size == SIZES[usize::from(*ty)] && usize::from(size) <= len
}

// Enhanced GREv1 carrying PPP requires K and S. An acknowledgment may
// accompany data, but an ACK-only frame is not data evidence.
pub(super) fn data(bytes: &[u8], len: usize) -> bool {
    let [0x30, ver @ (1 | 0x81), 0x88, 0x0b, hi, lo, ch, cl, ..] = bytes else {
        return false;
    };
    let header = if *ver == 1 { 12 } else { 16 };
    ch | cl != 0
        && usize::from(u16::from_be_bytes([*hi, *lo])) + header == len
        && bytes.get(header..).is_some_and(super::ppp)
}
