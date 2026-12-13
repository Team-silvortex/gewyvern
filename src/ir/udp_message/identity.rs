//! Envelope checks on synthetic UDP facts only. Never decode identities,
//! authenticators, attribute values, ticket contents or encrypted data.
use super::{PacketDir, UdpMessageKind};
use PacketDir::{Egress, Ingress};
use UdpMessageKind::*;

#[derive(Clone, Copy)]
pub(crate) struct Observation {
    code: u8,
    pub identifier: Option<u8>,
    pub selected: bool,
}

impl Observation {
    pub(crate) fn answers(self, request: Self) -> bool {
        match request.identifier {
            Some(id) => self.identifier == Some(id),
            None => matches!((request.code, self.code), (10, 11 | 30) | (12, 13 | 30)),
        }
    }
}

pub(super) fn parse(
    kind: UdpMessageKind,
    dir: PacketDir,
    bytes: &[u8],
    len: usize,
) -> Option<Observation> {
    let (request, reply) = match kind {
        KerberosAs => (10, 11),
        KerberosTgs => (12, 13),
        KerberosAsError => (10, 30),
        RadiusAccess => (1, 2),
        RadiusDenied => (1, 3),
        RadiusChallenge => (1, 11),
        _ => return None,
    };
    // Keep other valid exchanges visible to correlation even when they are
    // not stages of this entry. A Challenge can retire a pending Access, etc.
    let (code, identifier) = if matches!(kind, RadiusAccess | RadiusDenied | RadiusChallenge) {
        let (code, id) = radius(bytes, len)?;
        if !matches!((dir, code), (Egress, 1) | (Ingress, 2 | 3 | 11)) {
            return None;
        }
        (code, Some(id))
    } else {
        if bytes.len() != len {
            return None;
        }
        let code = kerberos(bytes)?;
        if !matches!((dir, code), (Egress, 10 | 12) | (Ingress, 11 | 13 | 30)) {
            return None;
        }
        (code, None)
    };
    Some(Observation {
        code,
        identifier,
        selected: code == if dir == Egress { request } else { reply },
    })
}

// RFC 2865 sections 3 and 5: ignore trailing datagram padding, but require
// every declared attribute to be within the sampled message.
fn radius(bytes: &[u8], wire_len: usize) -> Option<(u8, u8)> {
    let [code, id, hi, lo, ..] = bytes else {
        return None;
    };
    let len = usize::from(u16::from_be_bytes([*hi, *lo]));
    if !(20..=4096).contains(&len) || len > wire_len {
        return None;
    }
    let mut attrs = bytes.get(20..len)?;
    while !attrs.is_empty() {
        let [ty, n, ..] = attrs else {
            return None;
        };
        if *ty == 0 || *n < 3 {
            return None;
        }
        attrs = attrs.get(usize::from(*n)..)?;
    }
    Some((*code, *id))
}

// The sample bound rules out any canonical DER length wider than two octets.
fn field<'a>(input: &mut &'a [u8], tag: u8) -> Option<&'a [u8]> {
    let tail = input.strip_prefix(&[tag])?;
    let (len, body) = match tail {
        [n @ 0..=127, rest @ ..] => (usize::from(*n), rest),
        [0x81, n @ 128..=255, rest @ ..] => (usize::from(*n), rest),
        [0x82, hi, lo, rest @ ..] if *hi != 0 => {
            (usize::from(u16::from_be_bytes([*hi, *lo])), rest)
        }
        _ => return None,
    };
    let (value, rest) = body.split_at_checked(len)?;
    *input = rest;
    Some(value)
}

fn single(mut bytes: &[u8], tag: u8) -> Option<&[u8]> {
    let value = field(&mut bytes, tag)?;
    (bytes.is_empty() && !value.is_empty()).then_some(value)
}

// RFC 4120 section 5. Check explicit wrappers in order, not the opaque
// values inside the named fields. No recursion or allocation on wire lengths.
fn kerberos(bytes: &[u8]) -> Option<u8> {
    let tag = *bytes.first()?;
    let mut fields = single(single(bytes, tag)?, 0x30)?;
    let code = tag & 31;
    let first = match tag {
        0x6a | 0x6c => 1,
        0x6b | 0x6d | 0x7e => 0,
        _ => return None,
    };
    if field(&mut fields, 0xa0 + first)? != [2, 1, 5]
        || field(&mut fields, 0xa1 + first)? != [2, 1, code]
    {
        return None;
    }
    // (context number, inner tag, required) for the remaining outer fields.
    let layout: &[(u8, u8, bool)] = match code {
        10 | 12 => &[(3, 0x30, false), (4, 0x30, true)],
        11 | 13 => &[
            (2, 0x30, false),
            (3, 0x1b, true),
            (4, 0x30, true),
            (5, 0x61, true),
            (6, 0x30, true),
        ],
        _ => &[
            (2, 0x18, false),
            (3, 2, false),
            (4, 0x18, true),
            (5, 2, true),
            (6, 2, true),
            (7, 0x1b, false),
            (8, 0x30, false),
            (9, 0x1b, true),
            (10, 0x30, true),
            (11, 0x1b, false),
            (12, 4, false),
        ],
    };
    for &(index, inner, required) in layout {
        let outer = 0xa0 + index;
        if required || fields.first() == Some(&outer) {
            single(field(&mut fields, outer)?, inner)?;
        }
    }
    fields.is_empty().then_some(code)
}
