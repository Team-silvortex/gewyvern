//! RFC 5424 and classic BSD header candidates. Message content and
//! structured data values are deliberately outside this classification.
use crate::ledger::{FactEnvelope, FactKind, PacketDir};

pub(super) const MAX_SAMPLE: usize = 512;

fn number(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

enum Format {
    Modern,
    Classic,
}

struct Header {
    format: Format,
    severity: usize,
}

fn parse(bytes: &[u8], len: usize) -> Option<Header> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest.iter().take(4).position(|&b| b == b'>')?;
    let priority = number(&rest[..end])?;
    if (end > 1 && rest[0] == b'0') || priority > 191 {
        return None;
    }
    let body = &rest[end + 1..];
    let format = if let Some(header) = body.strip_prefix(b"1 ") {
        modern(header, bytes.len() == len).then_some(Format::Modern)?
    } else {
        classic(body).then_some(Format::Classic)?
    };
    Some(Header {
        format,
        severity: priority % 8,
    })
}

pub(super) fn message(bytes: &[u8], len: usize) -> bool {
    parse(bytes, len).is_some()
}

fn field(bytes: &[u8], max: usize) -> bool {
    (1..=max).contains(&bytes.len()) && bytes.iter().all(u8::is_ascii_graphic)
}

fn modern(mut bytes: &[u8], complete: bool) -> bool {
    for (i, max) in [32, 255, 48, 128, 32].into_iter().enumerate() {
        let Some(end) = bytes.iter().position(|&b| b == b' ') else {
            return false;
        };
        let value = &bytes[..end];
        if !field(value, max) || (i == 0 && value != b"-" && !timestamp(value)) {
            return false;
        }
        bytes = &bytes[end + 1..];
    }
    // Check the structured-data boundary, not the contents of SD-PARAM.
    match bytes {
        // A '-' exactly at the end of a prefix may be followed by a non-space.
        b"-" => complete,
        [b'-', b' ', ..] => true,
        [b'[', id, tail @ ..] => {
            id.is_ascii_graphic() && !b"=\"]".contains(id) && tail.contains(&b']')
        }
        _ => false,
    }
}

fn clock(bytes: &[u8]) -> bool {
    bytes.len() == 8
        && bytes[2] == b':'
        && bytes[5] == b':'
        && matches!(number(&bytes[..2]), Some(0..=23))
        && matches!(number(&bytes[3..5]), Some(0..=59))
        && matches!(number(&bytes[6..]), Some(0..=59))
}

// Syntax and component ranges only, not calendar or clock validation.
fn timestamp(s: &[u8]) -> bool {
    if s.len() < 20
        || s[4] != b'-'
        || s[7] != b'-'
        || s[10] != b'T'
        || number(&s[..4]).is_none()
        || !matches!(number(&s[5..7]), Some(1..=12))
        || !matches!(number(&s[8..10]), Some(1..=31))
        || !clock(&s[11..19])
    {
        return false;
    }
    let mut zone = &s[19..];
    if let Some(frac) = zone.strip_prefix(b".") {
        let n = frac.iter().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=6).contains(&n) {
            return false;
        }
        zone = &frac[n..];
    }
    zone == b"Z"
        || (matches!(zone, [b'+' | b'-', _, _, b':', _, _])
            && matches!(number(&zone[1..3]), Some(0..=23))
            && matches!(number(&zone[4..]), Some(0..=59)))
}

fn classic(bytes: &[u8]) -> bool {
    if bytes.len() < 18
        || !matches!(
            &bytes[..3],
            b"Jan"
                | b"Feb"
                | b"Mar"
                | b"Apr"
                | b"May"
                | b"Jun"
                | b"Jul"
                | b"Aug"
                | b"Sep"
                | b"Oct"
                | b"Nov"
                | b"Dec"
        )
        || bytes[3] != b' '
        || bytes[6] != b' '
        || bytes[15] != b' '
        || !clock(&bytes[7..15])
    {
        return false;
    }
    let day = &bytes[4..6];
    let host = &bytes[16..];
    matches!(number(day.strip_prefix(b" ").unwrap_or(day)), Some(1..=31))
        && host
            .iter()
            .position(|&b| b == b' ')
            .is_some_and(|i| field(&host[..i], 255))
}

pub(super) fn tcp(bytes: &[u8], len: usize) -> bool {
    if bytes.first().is_some_and(u8::is_ascii_digit) {
        let Some(n) = bytes.iter().position(|&b| b == b' ') else {
            return false;
        };
        return bytes[0] != b'0'
            && number(&bytes[..n]) == Some(len - n - 1)
            && message(&bytes[n + 1..], len - n - 1);
    }
    // Non-transparent framing requires the delimiter itself in the sample.
    let Some(frame) = bytes.strip_suffix(b"\n") else {
        return false;
    };
    let frame = frame.strip_suffix(b"\r").unwrap_or(frame);
    bytes.len() == len
        && !frame.contains(&b'\n')
        && !frame.contains(&b'\r')
        && message(frame, frame.len())
}

// One complete leading TLS record containing a ClientHello-shaped handshake.
// The two length fields exclude different headers. No secrets or extensions
// are interpreted, and the port is not proof of encrypted log delivery.
pub(super) fn client_hello(bytes: &[u8], len: usize) -> bool {
    let [22, 3, 1..=3, hi, lo, 1, 0, a, b, 3, 1..=3] = bytes else {
        return false;
    };
    let record = usize::from(u16::from_be_bytes([*hi, *lo]));
    let hello = usize::from(u16::from_be_bytes([*a, *b]));
    (41..=16380).contains(&hello) && hello + 4 == record && record + 5 <= len
}

/// Counts observations, not unique messages or proof of delivery. No free-form
/// field from the header, structured data or message enters the summary.
#[derive(Default, serde::Serialize)]
pub struct SyslogUdpCounts {
    outbound_datagrams: usize,
    rfc5424_headers: usize,
    bsd_headers: usize,
    unclassified: usize,
    partial_samples: usize,
    severity_counts: [usize; 8],
}

impl SyslogUdpCounts {
    pub fn from_facts(facts: &[FactEnvelope]) -> Self {
        let mut counts = Self::default();
        let mut buf = [0; MAX_SAMPLE];
        for fact in facts {
            let FactKind::PacketMeta(packet) = &fact.kind else {
                continue;
            };
            let Some((bytes, len)) =
                super::UdpMessageKind::SyslogUdp.sample(PacketDir::Egress, packet, &mut buf)
            else {
                continue;
            };
            counts.outbound_datagrams += 1;
            counts.partial_samples += usize::from(bytes.len() < len);
            if let Some(header) = parse(bytes, len) {
                match header.format {
                    Format::Modern => counts.rfc5424_headers += 1,
                    Format::Classic => counts.bsd_headers += 1,
                }
                counts.severity_counts[header.severity] += 1;
            } else {
                counts.unclassified += 1;
            }
        }
        counts
    }
}
