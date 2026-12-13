//! Envelope checks on synthetic UDP facts only. Never decode identities,
//! authenticators, attribute values, ticket contents or encrypted data.
use super::{PacketDir, UdpMessageKind};
use PacketDir::{Egress, Ingress};
use UdpMessageKind::*;

#[derive(Clone, Copy)]
pub(crate) struct Observation<'a> {
    pub code: u8,
    pub identifier: Option<u8>,
    pub marker: Option<&'a [u8]>,
    pub selected: bool,
}

pub(crate) struct Pair {
    pub request: (&'static str, u8),
    pub reply: (&'static str, u8),
    pub operation: Option<UdpMessageKind>,
}

impl UdpMessageKind {
    // The same catalog checks packet direction, identifies visible stages,
    // and tells the language which other results must retire requests.
    pub(crate) fn identity_pairs(self) -> &'static [Pair] {
        const ACCESS: (&str, u8) = ("access_request", 1);
        const AS: (&str, u8) = ("as_request", 10);
        const TGS: (&str, u8) = ("tgs_request", 12);
        const ERROR: (&str, u8) = ("error", 30);
        match self {
            RadiusAccess | RadiusDenied | RadiusChallenge => &[
                Pair {
                    request: ACCESS,
                    reply: ("access_accept", 2),
                    operation: Some(RadiusAccess),
                },
                Pair {
                    request: ACCESS,
                    reply: ("access_reject", 3),
                    operation: Some(RadiusDenied),
                },
                Pair {
                    request: ACCESS,
                    reply: ("access_challenge", 11),
                    operation: Some(RadiusChallenge),
                },
            ],
            KerberosAs | KerberosTgs | KerberosAsError => &[
                Pair {
                    request: AS,
                    reply: ("as_reply", 11),
                    operation: Some(KerberosAs),
                },
                Pair {
                    request: AS,
                    reply: ERROR,
                    operation: Some(KerberosAsError),
                },
                Pair {
                    request: TGS,
                    reply: ("tgs_reply", 13),
                    operation: Some(KerberosTgs),
                },
                Pair {
                    request: TGS,
                    reply: ERROR,
                    operation: None,
                },
            ],
            _ => &[],
        }
    }
}

pub(super) fn parse(
    kind: UdpMessageKind,
    dir: PacketDir,
    bytes: &[u8],
    len: usize,
) -> Option<Observation<'_>> {
    // Keep other valid exchanges visible to correlation even when they are
    // not stages of this entry. A Challenge can retire a pending Access, etc.
    let (code, identifier, marker) =
        if matches!(kind, RadiusAccess | RadiusDenied | RadiusChallenge) {
            let (code, id, marker) = radius(bytes, len)?;
            (code, Some(id), marker)
        } else {
            if bytes.len() != len {
                return None;
            }
            (kerberos(bytes)?, None, None)
        };
    let mut selected = None;
    for pair in kind.identity_pairs() {
        let expected = match dir {
            Egress => pair.request.1,
            Ingress => pair.reply.1,
        };
        if code == expected {
            selected = Some(selected.unwrap_or(false) || pair.operation == Some(kind));
        }
    }
    Some(Observation {
        code,
        identifier,
        marker,
        selected: selected?,
    })
}

// RFC 2865 sections 3 and 5: ignore trailing datagram padding, but require
// every declared attribute to be within the sampled message.
fn radius(bytes: &[u8], wire_len: usize) -> Option<(u8, u8, Option<&[u8]>)> {
    let [code, id, hi, lo, ..] = bytes else {
        return None;
    };
    let len = usize::from(u16::from_be_bytes([*hi, *lo]));
    if !(20..=4096).contains(&len) || len > wire_len {
        return None;
    }
    let mut attrs = bytes.get(20..len)?;
    let mut marker = None;
    let mut duplicate = false;
    while !attrs.is_empty() {
        let [ty, n, ..] = attrs else {
            return None;
        };
        if *ty == 0 || *n < 3 {
            return None;
        }
        let (attribute, rest) = attrs.split_at_checked(usize::from(*n))?;
        // RFC 2865 section 5.24: compare one opaque State, never interpret
        // its contents. Duplicates invalidate the link, not the envelope.
        if *ty == 24 && matches!(*code, 1 | 11) {
            duplicate |= marker.replace(&attribute[2..]).is_some();
        }
        attrs = rest;
    }
    // Empty is an unusable projection, distinct from a first request with
    // no marker. An ambiguous carry-in must not start a whole-chain clock.
    Some((*code, *id, if duplicate { Some(&[][..]) } else { marker }))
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
