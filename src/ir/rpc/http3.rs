use super::Frame;

// Input starts with a decoded, length-bearing QUIC STREAM frame at offset
// zero. UDP ciphertext and a STREAM tag without bytes cannot identify HTTP/3.
pub(super) fn stream_data(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let [0x0a | 0x0b, mut_rest @ ..] = bytes else {
        return None;
    };
    let mut rest = mut_rest;
    let stream = varint(&mut rest)?;
    if stream % 4 != 0 {
        return None;
    }
    Some((stream, sized(&mut rest)?))
}

pub(super) fn parse(bytes: &[u8], request: bool) -> Option<Frame> {
    let (stream, mut data) = stream_data(bytes)?;
    if varint(&mut data)? != 1 {
        return None;
    }
    let fields = sized(&mut data)?.strip_prefix(&[0, 0])?;
    if request {
        request_fields(fields)?;
    } else if !matches!(fields, [0xd9..=0xdc] | [0xff, 1..=8]) {
        return None;
    }
    Some(Frame {
        stream,
        ..Frame::default()
    })
}

// No dynamic references. Only static methods, schemes, "/" or a short
// literal path, and a literal authority using a static name reference.
pub(super) struct Request<'a> {
    pub method: u8,
    pub scheme: u8,
    pub path: &'a [u8],
    pub authority: &'a [u8],
}

pub(super) fn request_fields(mut fields: &[u8]) -> Option<Request<'_>> {
    let (mut method, mut scheme, mut path, mut authority) = (None, None, None, None);
    while let Some((&tag, rest)) = fields.split_first() {
        fields = rest;
        match tag {
            0xd0..=0xd5 if method.is_none() => method = Some(tag),
            0xd6 | 0xd7 if scheme.is_none() => scheme = Some(tag),
            0xc1 if path.is_none() => path = Some(b"/".as_slice()),
            0x50 | 0x51 => {
                let (&len, rest) = fields.split_first()?;
                if !(1..127).contains(&len) {
                    return None;
                }
                let (value, tail) = rest.split_at_checked(usize::from(len))?;
                if !value.iter().all(u8::is_ascii_graphic) {
                    return None;
                }
                fields = tail;
                match tag {
                    0x50 if authority.is_none() => authority = Some(value),
                    0x51 if path.is_none() && value.starts_with(b"/") => path = Some(value),
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    Some(Request {
        method: method?,
        scheme: scheme?,
        path: path?,
        authority: authority?,
    })
}

pub(super) fn varint(input: &mut &[u8]) -> Option<u64> {
    let (&first, rest) = input.split_first()?;
    let mut value = u64::from(first & 63);
    let (tail, remain) = rest.split_at_checked((1 << (first >> 6)) - 1)?;
    for b in tail {
        value = value << 8 | u64::from(*b);
    }
    *input = remain;
    Some(value)
}

pub(super) fn sized<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = usize::try_from(varint(input)?).ok()?;
    let (data, rest) = input.split_at_checked(len)?;
    *input = rest;
    Some(data)
}
