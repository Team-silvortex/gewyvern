//! Prepared tunnel facts. UDP fixtures exercise the same direction and prefix
//! conversion as captured datagrams without creating a network interface.
use super::{control::packet, route_fact};
use gewyvern::dsl::compile_file;
use gewyvern::export::ExportBundle;
use gewyvern::ledger::{FactEnvelope, FactId, FactKind, PacketDir, SessionId};
use gewyvern::packet_capture::{CapturedUdpDatagram, MAX_UDP_CAPTURE_PREFIX, PacketObservation};
use gewyvern::runtime::{RuntimeSession, SessionConfig};
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

pub fn gre_packet_fact(id: u64, dir: PacketDir, bytes: &[u8]) -> FactEnvelope {
    packet(id, None, dir, 0x0800, 47, bytes)
}

pub fn ipsec_packet_fact(id: u64, dir: PacketDir, protocol: u8) -> FactEnvelope {
    let header: &[u8] = match protocol {
        50 => &[0, 0, 1, 2, 0, 0, 0, 1],
        51 => &[6, 4, 0, 0, 0, 0, 1, 2, 0, 0, 0, 1],
        _ => panic!("unexpected protocol"),
    };
    let mut fact = packet(id, None, dir, 0x0800, protocol, header);
    let FactKind::PacketMeta(p) = &mut fact.kind else {
        unreachable!()
    };
    p.tot_len = 96;
    fact
}

pub fn wireguard(id: u64, cookie: u64, dir: PacketDir, ty: u8, index: u32) -> FactEnvelope {
    let mut header = vec![ty, 0, 0, 0];
    if ty == 2 {
        header.extend(0x1234_u32.to_le_bytes());
    }
    header.extend(index.to_le_bytes());
    if ty == 4 {
        header.extend(7u64.to_le_bytes());
    }
    let size = match ty {
        1 => 148,
        2 => 92,
        3 => 64,
        4 => 48,
        _ => panic!("unexpected message"),
    };
    let mut fact = packet(id, Some(cookie), dir, 0x0800, 17, &header);
    let FactKind::PacketMeta(p) = &mut fact.kind else {
        unreachable!()
    };
    p.local_port = Some(53000);
    p.remote_port = Some(51820);
    p.tot_len = 28 + size;
    fact
}

pub fn ipv4() -> [u8; 20] {
    [
        0x45, 0, 0, 20, 0, 0, 0, 0, 64, 1, 0, 0, 192, 0, 2, 1, 192, 0, 2, 2,
    ]
}

pub fn keyed_gre() -> Vec<u8> {
    let mut msg = vec![0x20, 0, 8, 0, 0, 0, 0, 42];
    msg.extend(ipv4());
    msg
}

pub const ETHERNET: [u8; 14] = [2, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0, 2, 8, 0];

pub fn vxlan() -> Vec<u8> {
    let mut msg = vec![8, 0, 0, 0, 1, 2, 3, 0];
    msg.extend(ETHERNET);
    msg.extend(ipv4());
    msg
}

pub fn geneve(options: &[u8]) -> Vec<u8> {
    assert!(options.len().is_multiple_of(4));
    let mut msg = vec![(options.len() / 4) as u8, 0, 0x65, 0x58, 1, 2, 3, 0];
    msg.extend(options);
    msg.extend(ETHERNET);
    msg.extend(ipv4());
    msg
}

pub fn udp(id: u64, dir: PacketDir, port: u16, bytes: &[u8]) -> FactEnvelope {
    let source = SocketAddr::from(([192, 0, 2, 1], 41000));
    let destination = SocketAddr::from(([192, 0, 2, 2], port));
    CapturedUdpDatagram {
        source,
        destination,
        ip_header_len: 20,
        total_len: 28 + bytes.len() as u32,
        payload_len: bytes.len() as u16,
        payload_prefix: &bytes[..bytes.len().min(MAX_UDP_CAPTURE_PREFIX)],
    }
    .into_fact(PacketObservation {
        id: FactId(id),
        session: SessionId(1),
        ts: SystemTime::UNIX_EPOCH + Duration::from_millis(id * 10),
        cpu: 0,
        ifindex: 2,
        netns: 1,
        socket_cookie: 42,
        direction: dir,
    })
    .unwrap()
}

pub fn gtpu_echo(id: u64, cookie: u64, dir: PacketDir, sequence: u16) -> FactEnvelope {
    let [a, b] = sequence.to_be_bytes();
    let mut msg = vec![0x32, 1, 0, 4, 0, 0, 0, 0, a, b, 0, 0];
    if dir == PacketDir::Ingress {
        msg[1] = 2;
        msg[3] = 6;
        msg.extend([14, 0]);
    }
    let mut fact = packet(id, Some(cookie), dir, 0x0800, 17, &msg);
    let FactKind::PacketMeta(p) = &mut fact.kind else {
        unreachable!()
    };
    p.remote_port = Some(2152);
    fact
}

pub fn l2tp_hello() -> [u8; 20] {
    [
        0xc8, 2, 0, 20, 0, 1, 0, 0, 0, 1, 0, 0, 0x80, 8, 0, 0, 0, 0, 0, 6,
    ]
}

pub fn pptp_control_packet(id: u64, cookie: u64, dir: PacketDir) -> FactEnvelope {
    let mut msg = vec![0, 16, 0, 1, 0x1a, 0x2b, 0x3c, 0x4d, 0, 5, 0, 0, 0, 0, 0, 1];
    if dir == PacketDir::Ingress {
        msg[1] = 20;
        msg[9] = 6;
        msg.extend([1, 0, 0, 0]);
    }
    let mut fact = packet(id, Some(cookie), dir, 0x0800, 6, &msg);
    let FactKind::PacketMeta(p) = &mut fact.kind else {
        unreachable!()
    };
    p.remote_port = Some(1723);
    fact
}

pub fn run_overlay_path(path: &str, port: u16) -> ExportBundle {
    let config = SessionConfig::for_binding(compile_file(path).unwrap()).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    session.ingest(route_fact(1, 42, 2));
    for (id, dir) in [(2, PacketDir::Egress), (3, PacketDir::Ingress)] {
        session.ingest(match port {
            4789 => udp(id, dir, port, &vxlan()),
            6081 => udp(id, dir, port, &geneve(&[1, 2, 3, 0])),
            1701 => udp(id, dir, port, &l2tp_hello()),
            _ => panic!("unexpected overlay port"),
        });
    }
    session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(80));
    session.export_bundle()
}
