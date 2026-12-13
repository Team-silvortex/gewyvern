//! Synthetic payloads only. No socket is created by these fixtures.
use super::control::packet;
use gewyvern::ledger::{FactEnvelope, FactKind, PacketDir};

pub const SEARCH: &[u8] = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: upnp:rootdevice\r\n\r\n";
pub const RESPONSE: &[u8] =
    b"HTTP/1.1 200 OK\r\nST: upnp:rootdevice\r\nUSN: uuid:fixture::upnp:rootdevice\r\n\r\n";
pub const NOTIFY: &[u8] = b"NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nNT: upnp:rootdevice\r\nNTS: ssdp:byebye\r\nUSN: uuid:fixture::upnp:rootdevice\r\n\r\n";

pub fn datagram(
    id: u64,
    cookie: u64,
    dir: PacketDir,
    ports: (u16, u16),
    bytes: &[u8],
) -> FactEnvelope {
    let mut fact = packet(id, Some(cookie), dir, 0x0800, 17, bytes);
    let FactKind::PacketMeta(p) = &mut fact.kind else {
        unreachable!()
    };
    p.local_port = Some(ports.0);
    p.remote_port = Some(ports.1);
    fact
}

pub fn coap(id: u64, cookie: u64, dir: PacketDir, local_port: u16, code: u8) -> FactEnvelope {
    let first = if dir == PacketDir::Egress { 0x40 } else { 0x60 };
    datagram(
        id,
        cookie,
        dir,
        (local_port, 5683),
        &[first, code, 0x12, 0x34],
    )
}

pub fn ssdp(id: u64, cookie: u64, dir: PacketDir, bytes: &[u8]) -> FactEnvelope {
    datagram(id, cookie, dir, (49000, 1900), bytes)
}

pub fn tftp(id: u64, cookie: u64, dir: PacketDir, opcode: u16) -> FactEnvelope {
    let bytes: &[u8] = match opcode {
        1 => b"\0\x01fixture\0octet\0",
        2 => b"\0\x02fixture\0netascii\0",
        3 => &[0, 3, 0, 1, 0x42],
        4 => &[0, 4, 0, 0],
        5 => b"\0\x05\0\x01missing\0",
        _ => panic!("unexpected opcode"),
    };
    datagram(
        id,
        cookie,
        dir,
        (58000, if dir == PacketDir::Egress { 69 } else { 31001 }),
        bytes,
    )
}
