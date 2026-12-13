use crate::ledger::PacketDir;

// TS 29.281, unextended GTPv1-U Echo. Length excludes the first eight
// octets; the sequence number is present even when it is zero.
pub(super) fn sequence(dir: PacketDir, bytes: &[u8], len: usize) -> Option<u16> {
    let [0x32, ty, hi, lo, 0, 0, 0, 0, a, b, 0, 0, ies @ ..] = bytes else {
        return None;
    };
    if bytes.len() != len || usize::from(u16::from_be_bytes([*hi, *lo])) != bytes.len() - 8 {
        return None;
    }
    let ies = match (dir, *ty, ies) {
        (PacketDir::Egress, 1, request) => request,
        // Recovery is mandatory in the response. Ignore the restart counter.
        (PacketDir::Ingress, 2, [14, _, rest @ ..]) => rest,
        _ => return None,
    };
    let ies = ies
        .strip_prefix(&[231, 0, 4])
        .map_or(Some(ies), |v| v.get(4..))?;
    match ies {
        [] => {}
        [255, hi, lo, value @ ..]
            if value.len() >= 2 && value.len() == usize::from(u16::from_be_bytes([*hi, *lo])) => {}
        _ => return None,
    }
    Some(u16::from_be_bytes([*a, *b]))
}
