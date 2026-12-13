//! Synthetic, redacted messages. No sockets, authentication data or relay traffic.
use super::udp_quic_meta_fact_with_payload_bytes;
use gewyvern::ledger::{
    FactEnvelope,
    PacketDir::{self, Egress, Ingress},
    QuicFrameType,
};

pub const UPGRADE:&[u8]=b"GET /chat HTTP/1.1\r\nHost: example.test\r\nConnection: keep-alive, Upgrade\r\nUpgrade: WebSocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
pub const SWITCH:&[u8]=b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n";

pub fn hello(names: &[u8]) -> Vec<u8> {
    let mut data = super::messages::client_hello();
    let n = names.len() as u8;
    data.extend([0, n + 6, 0, 16, 0, n + 2, 0, n]);
    data.extend(names);
    data[4] += n + 8;
    data[8] += n + 8;
    data
}

pub fn hy2(
    id: u64,
    cookie: u64,
    local: u16,
    dir: PacketDir,
    kind: QuicFrameType,
    bytes: &[u8],
) -> FactEnvelope {
    let offsets: Vec<_> = (0..).zip(bytes.iter().copied()).collect();
    udp_quic_meta_fact_with_payload_bytes(
        id,
        cookie,
        dir,
        Some(local),
        Some(443),
        false,
        None,
        vec![kind],
        &offsets,
    )
}

pub fn auth(id: u64, cookie: u64, local: u16, dir: PacketDir) -> FactEnvelope {
    let fields: &[u8] = match dir {
        Egress => b"\x00\x00\xd4\xd7\x50\x08hysteria\x51\x05/auth",
        Ingress => b"\x00\x00\x5f\x09\x03233\x27\x05hysteria-udp\x04true",
    };
    let n = fields.len() as u8;
    let mut data = vec![11, 4, n + 2, 1, n];
    data.extend(fields);
    hy2(id, cookie, local, dir, QuicFrameType::Stream, &data)
}

pub fn relay(id: u64, cookie: u64, local: u16, dir: PacketDir, udp: bool) -> FactEnvelope {
    if udp {
        let packet = if dir == Egress { 2 } else { 9 };
        let mut data = vec![0x31, 19, 0, 0, 0, 42, 0, packet, 0, 1, 9];
        data.extend(b"a.test:80xy");
        hy2(id, cookie, local, dir, QuicFrameType::Datagram, &data)
    } else {
        let payload: &[u8] = match dir {
            Egress => b"\x44\x01\x09a.test:80\x00",
            Ingress => b"\x00\x00\x00",
        };
        let mut data = vec![10, 8, payload.len() as u8];
        data.extend(payload);
        hy2(id, cookie, local, dir, QuicFrameType::Stream, &data)
    }
}
