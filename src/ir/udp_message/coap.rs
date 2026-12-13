use crate::ledger::PacketDir;

// RFC 7252: CON with a piggybacked ACK, not a separate response.
// Both Message ID and the exact token (including its length) must match.
pub(super) fn parse(
    dir: PacketDir,
    bytes: &[u8],
    len: usize,
    request: u8,
    response: u8,
) -> Option<super::UdpObservation<'_>> {
    let [first, code, ..] = bytes else {
        return None;
    };
    let (header, expected) = match dir {
        PacketDir::Egress => (0x40, request),
        PacketDir::Ingress => (0x60, response),
    };
    let tkl = usize::from(first & 15);
    if first & 0xf0 != header || *code != expected || tkl > 8 {
        return None;
    }
    let end = 4 + tkl;
    let [hi, lo, token @ ..] = bytes.get(2..end)? else {
        return None;
    };
    let key = super::UdpObservation::Coap {
        message_id: u16::from_be_bytes([*hi, *lo]),
        token,
    };
    let mut options = &bytes[end..];
    let mut number = 0u16;
    while let Some((&start, rest)) = options.split_first() {
        // Once the marker is visible, only the wire length is needed.
        if start == 0xff {
            return (len > bytes.len() - rest.len()).then_some(key);
        }
        let (delta, rest) = extended(start >> 4, rest)?;
        let (size, rest) = extended(start & 15, rest)?;
        number = number.checked_add(u16::try_from(delta).ok()?)?;
        options = rest.get(size..)?;
    }
    (bytes.len() == len).then_some(key)
}

fn extended(n: u8, tail: &[u8]) -> Option<(usize, &[u8])> {
    match n {
        0..=12 => Some((usize::from(n), tail)),
        13 => Some((13 + usize::from(*tail.first()?), &tail[1..])),
        14 => {
            let [hi, lo, rest @ ..] = tail else {
                return None;
            };
            Some((269 + usize::from(u16::from_be_bytes([*hi, *lo])), rest))
        }
        _ => None,
    }
}
