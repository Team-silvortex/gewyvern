//! Inert test envelopes. Opaque values are placeholders, not valid tickets,
//! authenticators, preauthentication data or user attributes.
use super::udp_message::datagram;
use gewyvern::ledger::{FactEnvelope, PacketDir};

pub fn radius(code: u8, identifier: u8) -> Vec<u8> {
    let mut header = vec![code, identifier, 0, 20];
    header.resize(20, 0);
    header
}

pub fn der(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut data = vec![tag];
    match value.len() {
        n @ 0..=127 => data.push(n as u8),
        n @ 128..=255 => data.extend([0x81, n as u8]),
        n => {
            data.push(0x82);
            data.extend((n as u16).to_be_bytes());
        }
    }
    data.extend(value);
    data
}

pub fn envelope(tag: u8, fields: &[u8]) -> Vec<u8> {
    der(tag, &der(0x30, fields))
}

pub fn kerberos(tag: u8) -> Vec<u8> {
    let request = matches!(tag, 0x6a | 0x6c);
    let start = if request { 0xa1 } else { 0xa0 };
    let mut fields = vec![start, 3, 2, 1, 5, start + 1, 3, 2, 1, tag & 31];
    let mut add = |index: u8, ty, bytes: &[u8]| fields.extend(der(0xa0 + index, &der(ty, bytes)));
    match tag {
        0x6a | 0x6c => add(4, 0x30, &[5, 0]),
        0x6b | 0x6d => {
            add(3, 0x1b, b"-");
            add(4, 0x30, &[5, 0]);
            add(5, 0x61, &[0x30, 0]);
            add(6, 0x30, &[5, 0]);
        }
        0x7e => {
            add(4, 0x18, b"20000101000000Z");
            add(5, 2, &[0]);
            add(6, 2, &[25]);
            add(9, 0x1b, b"-");
            add(10, 0x30, &[5, 0]);
        }
        _ => panic!("unexpected envelope tag"),
    }
    envelope(tag, &fields)
}

pub fn packet(
    id: u64,
    cookie: u64,
    dir: PacketDir,
    local: u16,
    port: u16,
    code: u8,
) -> FactEnvelope {
    let body = match port {
        88 => kerberos(code),
        1812 => radius(code, 42),
        _ => panic!("unexpected service port"),
    };
    datagram(id, cookie, dir, (local, port), &body)
}
