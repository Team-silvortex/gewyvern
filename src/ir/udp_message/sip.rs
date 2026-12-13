//! Aligned SIP/2.0 UDP headers, RFC 3261 sections 7, 8 and 17.1.3.
//! Do not inspect bodies, authentication material or contact addresses.
use super::{PacketDir, UdpMessageKind};

pub(super) struct Transaction<'a> {
    branch: &'a str,
    call_id: &'a str,
    number: u32,
}

impl Transaction<'_> {
    pub(super) fn key(&self) -> Vec<u8> {
        // Method is fixed by the operation. NUL cannot occur in either field.
        let mut key = self.number.to_be_bytes().to_vec();
        key.extend(self.branch.as_bytes());
        key.push(0);
        key.extend(self.call_id.as_bytes());
        key
    }
}

fn branch(via: &str) -> Option<&str> {
    let mut parts = via.split(',').next()?.split(';');
    let sent_by = parts.next()?.strip_prefix("SIP/2.0/UDP ")?;
    if !token(sent_by) {
        return None;
    }
    let mut found = None;
    for part in parts {
        if let Some((name, value)) = part.trim().split_once('=')
            && name.eq_ignore_ascii_case("branch")
        {
            let v = value.strip_prefix("z9hG4bK")?;
            if !token(v) || found.replace(v).is_some() {
                return None;
            }
        }
    }
    found
}

fn token(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_graphic())
}

fn status(line: &str) -> Option<u16> {
    let (value, _) = line.strip_prefix("SIP/2.0 ")?.split_once(' ')?;
    if value.len() != 3 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|v| (100..=699).contains(v))
}

fn start(kind: UdpMessageKind, dir: PacketDir, line: &str, method: &str) -> bool {
    use UdpMessageKind::*;
    let expected = match kind {
        SipRegister => "REGISTER",
        SipInvite => "INVITE",
        SipBye => "BYE",
        SipResponse => return dir == PacketDir::Ingress && status(line).is_some(),
        Sip4xx | Sip5xx | Sip6xx => {
            let class = match kind {
                Sip4xx => 4,
                Sip5xx => 5,
                _ => 6,
            };
            return dir == PacketDir::Ingress && status(line).is_some_and(|s| s / 100 == class);
        }
        _ => return false,
    };
    if method != expected {
        return false;
    }
    match dir {
        PacketDir::Ingress => status(line) == Some(200),
        PacketDir::Egress => {
            let Some((verb, tail)) = line.split_once(' ') else {
                return false;
            };
            let Some(uri) = tail.strip_suffix(" SIP/2.0") else {
                return false;
            };
            verb == expected
                && token(uri)
                && uri
                    .split_once(':')
                    .is_some_and(|(scheme, value)| !scheme.is_empty() && !value.is_empty())
        }
    }
}

pub(super) fn parse(
    kind: UdpMessageKind,
    dir: PacketDir,
    bytes: &[u8],
    len: usize,
) -> Option<Transaction<'_>> {
    let end = bytes.windows(4).position(|s| s == b"\r\n\r\n")?;
    let mut lines = std::str::from_utf8(&bytes[..end]).ok()?.split("\r\n");
    let first = lines.next()?;
    if first.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    let (mut via, mut id, mut seq, mut from, mut to, mut length) =
        (None, None, None, None, None, None);
    for line in lines {
        let (name, value) = line.split_once(':')?;
        let value = value.trim_matches([' ', '\t']);
        if !token(name) || value.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
            return None;
        }
        let is = |long: &str, short: &str| {
            name.eq_ignore_ascii_case(long) || name.eq_ignore_ascii_case(short)
        };
        let slot = if is("Via", "v") {
            if via.is_some() {
                continue;
            }
            &mut via
        } else if is("Call-ID", "i") {
            &mut id
        } else if name.eq_ignore_ascii_case("CSeq") {
            &mut seq
        } else if is("From", "f") {
            &mut from
        } else if is("To", "t") {
            &mut to
        } else if is("Content-Length", "l") {
            &mut length
        } else {
            continue;
        };
        if value.is_empty() || slot.replace(value).is_some() {
            return None;
        }
    }
    if let Some(v) = length
        && (!v.bytes().all(|b| b.is_ascii_digit()) || v.parse::<usize>().ok()? != len - end - 4)
    {
        return None;
    }
    let mut seq = seq?.split_ascii_whitespace();
    let digits = seq.next()?;
    let method = seq.next()?;
    let call_id = id?;
    if from.is_none()
        || to.is_none()
        || seq.next().is_some()
        || !token(call_id)
        || !digits.bytes().all(|b| b.is_ascii_digit())
        || !start(kind, dir, first, method)
    {
        return None;
    }
    let number = digits.parse::<u32>().ok()?;
    if number > i32::MAX as u32 {
        return None;
    }
    Some(Transaction {
        branch: branch(via?)?,
        call_id,
        number,
    })
}
