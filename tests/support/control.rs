//! Offline control headers, without an Ethernet/IP wrapper or checksum validation.
use gewyvern::ledger::{
    CpuId, FactEnvelope, FactId, FactKind, PacketDir, PacketMetaFact, SessionId,
};
use std::time::{Duration, SystemTime};

pub fn arp_packet_fact(id: u64, dir: PacketDir, opcode: u8) -> FactEnvelope {
    let bytes = [
        0, 1, 8, 0, 6, 4, 0, opcode, 2, 0, 0, 0, 0, 1, 192, 0, 2, 1, 0, 0, 0, 0, 0, 0, 192, 0, 2, 2,
    ];
    packet(id, None, dir, 0x0806, 0, &bytes)
}

pub fn ndp_packet_fact(id: u64, dir: PacketDir, ty: u8) -> FactEnvelope {
    let mut bytes = [0; 24];
    bytes[0] = ty;
    bytes[8..12].copy_from_slice(&[0x20, 1, 0x0d, 0xb8]);
    bytes[23] = 1;
    packet(id, None, dir, 0x86dd, 58, &bytes)
}

pub fn icmp_packet_fact(id: u64, cookie: u64, dir: PacketDir, ty: u8) -> FactEnvelope {
    if ty == 3 {
        let mut bytes = [0; 36];
        bytes[0] = 3;
        bytes[1] = 3;
        bytes[8] = 0x45;
        bytes[11] = 28;
        bytes[17] = 17;
        packet(id, Some(cookie), dir, 0x0800, 1, &bytes)
    } else {
        packet(
            id,
            Some(cookie),
            dir,
            0x0800,
            1,
            &[ty, 0, 0, 0, 0, 42, 0, 1],
        )
    }
}

pub fn icmpv6_packet_fact(id: u64, cookie: u64, dir: PacketDir, ty: u8) -> FactEnvelope {
    if ty == 1 {
        let mut bytes = [0; 48];
        bytes[0] = 1;
        bytes[1] = 4;
        bytes[8] = 0x60;
        bytes[13] = 8;
        bytes[14] = 17;
        packet(id, Some(cookie), dir, 0x86dd, 58, &bytes)
    } else {
        packet(
            id,
            Some(cookie),
            dir,
            0x86dd,
            58,
            &[ty, 0, 0, 0, 0, 42, 0, 1],
        )
    }
}

pub fn bgp_packet_fact(id: u64, cookie: u64, dir: PacketDir, ty: u8) -> FactEnvelope {
    let mut msg = vec![0xff; 16];
    msg.extend([0, 19, ty]);
    if ty == 1 {
        msg[17] = 29;
        msg.extend([4, 0xfc, 0, 0, 90, 192, 0, 2, 1, 0]);
    }
    packet(id, Some(cookie), dir, 0x0800, 6, &msg)
}

pub fn ospf_packet_fact(id: u64, dir: PacketDir, ty: u8) -> FactEnvelope {
    let mut msg = vec![0; if ty == 1 { 44 } else { 32 }];
    let len = msg.len() as u8;
    msg[..8].copy_from_slice(&[2, ty, 0, len, 192, 0, 2, 1]);
    if ty == 1 {
        msg[24..30].copy_from_slice(&[255, 255, 255, 0, 0, 10]);
        msg[35] = 40;
    } else {
        msg[24..28].copy_from_slice(&[5, 220, 0, 7]);
        msg[31] = 1;
    }
    packet(id, None, dir, 0x0800, 89, &msg)
}

pub fn rip_packet_fact(id: u64, cookie: u64, dir: PacketDir, bytes: &[u8]) -> FactEnvelope {
    packet(id, Some(cookie), dir, 0x0800, 17, bytes)
}

pub fn rip_message(command: u8, metrics: &[u32]) -> Vec<u8> {
    let mut bytes = vec![command, 2, 0, 0];
    for (i, metric) in metrics.iter().enumerate() {
        bytes.extend([
            0, 2, 0, 0, 192, 0, 2, i as u8, 255, 255, 255, 255, 0, 0, 0, 0,
        ]);
        bytes.extend(metric.to_be_bytes());
    }
    bytes
}

pub(super) fn packet(
    id: u64,
    cookie: Option<u64>,
    dir: PacketDir,
    l3_proto: u16,
    l4_proto: u8,
    bytes: &[u8],
) -> FactEnvelope {
    let outer = match l3_proto {
        0x0800 => 20,
        0x86dd => 40,
        _ => 0,
    };
    let (transport, local_port, remote_port) = match l4_proto {
        6 => (20, Some(50179), Some(179)),
        17 => (8, Some(49152), Some(520)),
        _ => (0, None, None),
    };
    FactEnvelope {
        id: FactId(id),
        ts: SystemTime::UNIX_EPOCH + Duration::from_millis(id * 10),
        cpu: CpuId(0),
        ifindex: Some(2),
        session: SessionId(1),
        fragment_id: if l4_proto == 6 {
            "tcp_packet_meta_fragment"
        } else {
            "udp_packet_meta_fragment"
        }
        .into(),
        kind: FactKind::PacketMeta(PacketMetaFact {
            udp_offload: None,
            dhcpv6_endpoint: None,
            netns: 1,
            sk_cookie: cookie,
            dir,
            local_port,
            remote_port,
            payload_byte0: None,
            payload_byte1: None,
            payload_prefix2: None,
            payload_prefix4: None,
            payload_byte4: None,
            payload_byte5: None,
            payload_byte9: None,
            payload_byte10: None,
            payload_byte13: None,
            payload_bytes: (0..).zip(bytes.iter().copied()).collect(),
            l3_proto,
            l4_proto,
            tot_len: outer + transport + bytes.len() as u32,
            tcp_flags: 0,
            seq: None,
            ack: None,
            window: None,
        }),
    }
}
