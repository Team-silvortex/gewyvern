// Native ESP/AH only (RFCs 4303 and 4302). The low sequence word can
// wrap with extended sequences. Do not interpret it as replay evidence.
fn assigned_spi(bytes: &[u8]) -> bool {
    // SPI 0 and the reserved range 1..=255 are outside this subset.
    matches!(bytes, [a, b, c, _, ..] if a | b | c != 0)
}

pub(super) fn esp(bytes: &[u8], len: usize) -> bool {
    // Fixed SPI and sequence plus room for the aligned trailer.
    bytes.len() == 8 && assigned_spi(bytes) && len >= 12 && len.is_multiple_of(4)
}

pub(super) fn ah(bytes: &[u8], len: usize, ipv6: bool) -> bool {
    if bytes.len() != 12 || bytes[2..4] != [0; 2] || !assigned_spi(&bytes[4..8]) {
        return false;
    }
    let header = (usize::from(bytes[1]) + 2) * 4;
    // Require room for an ICV, but never sample or validate its contents.
    header >= 16 && header <= len && (!ipv6 || header.is_multiple_of(8))
}
