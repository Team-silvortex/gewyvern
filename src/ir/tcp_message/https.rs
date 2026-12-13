//! An offered HTTP ALPN is evidence of client intent, not TLS or HTTP success.
fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (value, rest) = bytes.split_at_checked(n)?;
    *bytes = rest;
    Some(value)
}

fn short<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = take(bytes, 1)?[0];
    take(bytes, n.into())
}

fn vector<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u16::from_be_bytes(take(bytes, 2)?.try_into().ok()?);
    take(bytes, n.into())
}

fn offer(bytes: &[u8]) -> Option<bool> {
    let [22, 3, 1..=3, hi, lo, 1, 0, a, b, 3, 3, rest @ ..] = bytes else {
        return None;
    };
    if usize::from(u16::from_be_bytes([*hi, *lo])) + 5 != bytes.len()
        || usize::from(u16::from_be_bytes([*a, *b])) + 9 != bytes.len()
    {
        return None;
    }
    let mut rest = rest;
    take(&mut rest, 32)?;
    if short(&mut rest)?.len() > 32 {
        return None;
    }
    let suites = vector(&mut rest)?;
    if suites.is_empty() || !suites.len().is_multiple_of(2) || !short(&mut rest)?.contains(&0) {
        return None;
    }
    let mut extensions = vector(&mut rest)?;
    if !rest.is_empty() {
        return None;
    }
    let mut offered = None;
    while !extensions.is_empty() {
        let kind = take(&mut extensions, 2)?;
        let mut ext = vector(&mut extensions)?;
        if kind != [0, 16] {
            continue;
        }
        if offered.is_some() {
            return None;
        }
        let mut names = vector(&mut ext)?;
        if names.is_empty() || !ext.is_empty() {
            return None;
        }
        let mut http = false;
        while !names.is_empty() {
            let protocol = short(&mut names)?;
            if protocol.is_empty() {
                return None;
            }
            http |= matches!(protocol, b"h2" | b"http/1.1");
        }
        offered = Some(http);
    }
    offered
}

pub(super) fn matches(bytes: &[u8]) -> bool {
    offer(bytes) == Some(true)
}
