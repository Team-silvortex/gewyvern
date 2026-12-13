use crate::ledger::PacketMetaFact;

// Both compact fields and offset samples can represent the same byte.
// A disagreement invalidates the observation instead of picking a winner.
pub(super) fn read_header(p: &PacketMetaFact, bytes: &mut [u8]) -> bool {
    read_prefix(p, bytes).len() == bytes.len()
}

pub(super) fn read_prefix<'a>(p: &PacketMetaFact, bytes: &'a mut [u8]) -> &'a [u8] {
    let mut fixed = [
        p.payload_byte0,
        p.payload_byte1,
        None,
        None,
        p.payload_byte4,
        p.payload_byte5,
        None,
        None,
        None,
        p.payload_byte9,
        p.payload_byte10,
        None,
        None,
        p.payload_byte13,
    ];
    let two = p.payload_prefix2.map(u16::to_be_bytes);
    let four = p.payload_prefix4.map(u32::to_be_bytes);
    for word in [two.as_ref().map(|b| &b[..]), four.as_ref().map(|b| &b[..])]
        .into_iter()
        .flatten()
    {
        for (slot, &byte) in fixed.iter_mut().zip(word) {
            if slot.replace(byte).is_some_and(|prev| prev != byte) {
                return &[];
            }
        }
    }
    let mut samples = p.payload_bytes.iter().peekable();
    let mut len = 0;
    for (i, out) in bytes.iter_mut().enumerate() {
        let compact = fixed.get(i).copied().flatten();
        let sampled = samples.next_if(|&(&offset, _)| usize::from(offset) == i);
        match (compact, sampled) {
            (Some(a), Some((_, &b))) if a != b => return &[],
            (None, None) => break,
            (Some(a), _) => *out = a,
            (None, Some((_, &b))) => *out = b,
        }
        len += 1;
    }
    &bytes[..len]
}

// Reject samples that claim bytes outside the declared payload, even if
// the protocol only needs a shorter header prefix.
pub(super) fn sample_fits(p: &PacketMetaFact, len: usize) -> bool {
    if p.payload_bytes
        .last_key_value()
        .is_some_and(|(&i, _)| usize::from(i) >= len)
        || (len < 2 && p.payload_prefix2.is_some())
        || (len < 4 && p.payload_prefix4.is_some())
    {
        return false;
    }
    [
        (0, p.payload_byte0),
        (1, p.payload_byte1),
        (4, p.payload_byte4),
        (5, p.payload_byte5),
        (9, p.payload_byte9),
        (10, p.payload_byte10),
        (13, p.payload_byte13),
    ]
    .into_iter()
    .all(|(i, value)| i < len || value.is_none())
}
