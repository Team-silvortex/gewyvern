use crate::ledger::PacketMetaFact;

// Both compact fields and offset samples can represent the same byte.
// A disagreement invalidates the observation instead of picking a winner.
pub(super) fn read_header(p: &PacketMetaFact, bytes: &mut [u8]) -> bool {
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
                return false;
            }
        }
    }
    let mut samples = p.payload_bytes.iter().peekable();
    for (i, out) in bytes.iter_mut().enumerate() {
        let compact = fixed.get(i).copied().flatten();
        let sampled = samples.next_if(|&(&offset, _)| usize::from(offset) == i);
        match (compact, sampled) {
            (Some(a), Some((_, &b))) if a != b => return false,
            (None, None) => return false,
            (Some(a), _) => *out = a,
            (None, Some((_, &b))) => *out = b,
        }
    }
    true
}
