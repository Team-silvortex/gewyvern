//! RFC 6455, aligned HTTP/1.1 headers or a single unextended frame.
use super::TcpMessageKind::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha1::{Digest, Sha1};

fn tokens(value: &str, expected: &str) -> bool {
    value
        .split(',')
        .any(|v| v.trim_matches([' ', '\t']).eq_ignore_ascii_case(expected))
}

// Compare the RFC 6455 challenge result, not a raw header value in exported IR.
pub(super) fn handshake(bytes: &[u8], request: bool) -> Option<[u8; 20]> {
    let block = std::str::from_utf8(bytes.strip_suffix(b"\r\n\r\n")?).ok()?;
    let mut lines = block.split("\r\n");
    let first = lines.next()?;
    if first.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    if request {
        let target = first.strip_prefix("GET ")?.strip_suffix(" HTTP/1.1")?;
        if !target.starts_with('/') || target.contains(' ') {
            return None;
        }
    } else if !first.starts_with("HTTP/1.1 101 ") {
        return None;
    }
    let (mut connection, mut upgrade, mut host, mut version, mut challenge) =
        (false, false, None, None, None);
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_graphic())
            || value.bytes().any(|b| b.is_ascii_control() && b != b'\t')
        {
            return None;
        }
        let value = value.trim_matches([' ', '\t']);
        let is = |s: &str| name.eq_ignore_ascii_case(s);
        let slot = if is("connection") {
            connection |= tokens(value, "upgrade");
            continue;
        } else if is("upgrade") {
            upgrade |= tokens(value, "websocket");
            continue;
        } else if is("host") {
            &mut host
        } else if is("sec-websocket-version") {
            &mut version
        } else if is(if request {
            "sec-websocket-key"
        } else {
            "sec-websocket-accept"
        }) {
            &mut challenge
        } else {
            continue;
        };
        if value.is_empty() || slot.replace(value).is_some() {
            return None;
        }
    }
    if !connection || !upgrade {
        return None;
    }
    let challenge = challenge?;
    if request {
        if host.is_none()
            || version != Some("13")
            || challenge.len() != 24
            || STANDARD.decode(challenge).ok()?.len() != 16
        {
            return None;
        }
        // SHA-1 here is the wire-specified transform, not a trust check.
        Some(
            Sha1::new()
                .chain_update(challenge.as_bytes())
                .chain_update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11")
                .finalize()
                .into(),
        )
    } else {
        STANDARD.decode(challenge).ok()?.try_into().ok()
    }
}

pub(super) fn frame(kind: super::TcpMessageKind, bytes: &[u8], len: usize) -> bool {
    let opcode = match kind {
        WsSendText | WsReceiveText => 1,
        WsSendBinary | WsReceiveBinary => 2,
        WsSendClose | WsReceiveClose => 8,
        _ => return false,
    };
    let [first, second, rest @ ..] = bytes else {
        return false;
    };
    let masked = matches!(kind, WsSendText | WsSendBinary | WsSendClose);
    if *first != (0x80 | opcode) || (*second & 128 != 0) != masked {
        return false;
    }
    let (size, header) = match second & 127 {
        126 => {
            let [a, b, ..] = rest else {
                return false;
            };
            let n = usize::from(u16::from_be_bytes([*a, *b]));
            if n < 126 {
                return false;
            }
            (n, 4)
        }
        // A 64-bit length cannot be minimally encoded in one supported IP packet.
        127 => return false,
        n => (n as usize, 2),
    };
    let header = header + if masked { 4 } else { 0 };
    bytes.len() >= header && len == header + size && (opcode != 8 || (size != 1 && size <= 125))
}
