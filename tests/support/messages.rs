//! Offline header fixtures, with no command arguments or user data.
use super::control::packet;
use gewyvern::ledger::{FactEnvelope, FactKind, PacketDir};

pub fn tcp(
    id: u64,
    cookie: u64,
    local: u16,
    remote: u16,
    dir: PacketDir,
    bytes: &[u8],
) -> FactEnvelope {
    let mut fact = packet(id, Some(cookie), dir, 0x0800, 6, bytes);
    let FactKind::PacketMeta(p) = &mut fact.kind else {
        unreachable!()
    };
    p.local_port = Some(local);
    p.remote_port = Some(remote);
    p.tcp_flags = 0x18;
    if remote == 143 && dir == PacketDir::Egress {
        // Only the command prefix was sampled, not the arguments or CRLF.
        p.tot_len += 8;
    }
    fact
}

pub fn sip(method: &str, status: Option<u16>) -> Vec<u8> {
    let start = match status {
        None => format!("{method} sip:example.test SIP/2.0"),
        Some(code) => format!("SIP/2.0 {code} Fixture"),
    };
    format!("{start}\r\nVia: SIP/2.0/UDP example.test;branch=z9hG4bK-fixture\r\nMax-Forwards: 70\r\nFrom: <sip:from@example.test>;tag=a\r\nTo: <sip:to@example.test>\r\nCall-ID: sample@example.test\r\nCSeq: 42 {method}\r\nContent-Length: 0\r\n\r\n").into_bytes()
}

pub fn client_hello() -> Vec<u8> {
    let mut tls = vec![22, 3, 1, 0, 45, 1, 0, 0, 41, 3, 3];
    tls.resize(43, 0);
    tls.extend([0, 0, 2, 0, 47, 1, 0]);
    tls
}
