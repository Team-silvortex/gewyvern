//! Synthetic decoded frames. No credentials, sockets or live traffic.
use super::*;

pub(super) fn demo(base: SystemTime, operation: &str) -> Vec<FactEnvelope> {
    let mut facts = vec![
        FactEnvelope {
            id: FactId(1),
            ts: base,
            cpu: CpuId(0),
            ifindex: Some(3),
            session: SessionId(2),
            fragment_id: "sock_lineage_fragment".into(),
            kind: FactKind::SockLineage(SockLineageFact {
                netns: 1,
                sk_cookie: 188,
                pid: 4242,
                tid: 4242,
                cgroup_id: 4242,
                comm: {
                    let mut comm = [0u8; 16];
                    comm[..8].copy_from_slice(b"hysteria");
                    comm
                },
            }),
        },
        route_fact(2, base + Duration::from_millis(10), 188, 3, SessionId(2)),
        FactEnvelope {
            id: FactId(3),
            ts: base + Duration::from_millis(20),
            cpu: CpuId(0),
            ifindex: Some(3),
            session: SessionId(2),
            fragment_id: "udp_packet_meta_fragment".into(),
            kind: FactKind::PacketMeta(PacketMetaFact {
                udp_offload: None,
                dhcpv6_endpoint: None,
                netns: 1,
                sk_cookie: Some(188),
                dir: PacketDir::Egress,
                local_port: Some(42310),
                remote_port: Some(443),
                payload_byte0: Some(0xc3),
                payload_byte1: None,
                payload_prefix2: Some(0xc300),
                payload_prefix4: None,
                payload_byte4: None,
                payload_byte5: None,
                payload_byte9: None,
                payload_byte10: None,
                payload_byte13: None,
                payload_bytes: std::collections::BTreeMap::new(),
                l3_proto: 0x0800,
                l4_proto: 17,
                tot_len: 1300,
                tcp_flags: 0,
                seq: None,
                ack: None,
                window: None,
            }),
        },
        FactEnvelope {
            id: FactId(4),
            ts: base + Duration::from_millis(30),
            cpu: CpuId(0),
            ifindex: Some(3),
            session: SessionId(2),
            fragment_id: "udp_packet_meta_fragment".into(),
            kind: FactKind::QuicMeta(gewyvern::ledger::QuicMetaFact {
                netns: 1,
                sk_cookie: Some(188),
                dir: PacketDir::Egress,
                local_port: Some(42310),
                remote_port: Some(443),
                long_header: true,
                packet_type: Some(QuicPacketType::Initial),
                frame_types: vec![QuicFrameType::Crypto],
                payload_bytes: std::collections::BTreeMap::new(),
            }),
        },
        FactEnvelope {
            id: FactId(5),
            ts: base + Duration::from_millis(40),
            cpu: CpuId(0),
            ifindex: Some(3),
            session: SessionId(2),
            fragment_id: "udp_packet_meta_fragment".into(),
            kind: FactKind::PacketMeta(PacketMetaFact {
                udp_offload: None,
                dhcpv6_endpoint: None,
                netns: 1,
                sk_cookie: Some(188),
                dir: PacketDir::Ingress,
                local_port: Some(42310),
                remote_port: Some(443),
                payload_byte0: Some(0xe0),
                payload_byte1: None,
                payload_prefix2: None,
                payload_prefix4: None,
                payload_byte4: None,
                payload_byte5: None,
                payload_byte9: None,
                payload_byte10: None,
                payload_byte13: None,
                payload_bytes: std::collections::BTreeMap::new(),
                l3_proto: 0x0800,
                l4_proto: 17,
                tot_len: 220,
                tcp_flags: 0,
                seq: None,
                ack: None,
                window: None,
            }),
        },
        FactEnvelope {
            id: FactId(6),
            ts: base + Duration::from_millis(50),
            cpu: CpuId(0),
            ifindex: Some(3),
            session: SessionId(2),
            fragment_id: "udp_packet_meta_fragment".into(),
            kind: FactKind::QuicMeta(gewyvern::ledger::QuicMetaFact {
                netns: 1,
                sk_cookie: Some(188),
                dir: PacketDir::Ingress,
                local_port: Some(42310),
                remote_port: Some(443),
                long_header: true,
                packet_type: Some(QuicPacketType::Handshake),
                frame_types: vec![QuicFrameType::Crypto],
                payload_bytes: std::collections::BTreeMap::new(),
            }),
        },
    ];
    let mut push = |dir, kind, bytes: &[u8]| {
        let id = facts.len() as u64 + 1;
        facts.push(FactEnvelope {
            id: FactId(id),
            ts: base + Duration::from_millis((id - 1) * 10),
            cpu: CpuId(0),
            ifindex: Some(3),
            session: SessionId(2),
            fragment_id: "udp_packet_meta_fragment".into(),
            kind: FactKind::QuicMeta(gewyvern::ledger::QuicMetaFact {
                netns: 1,
                sk_cookie: Some(188),
                dir,
                local_port: Some(42310),
                remote_port: Some(443),
                long_header: false,
                packet_type: None,
                frame_types: vec![kind],
                payload_bytes: (0..).zip(bytes.iter().copied()).collect(),
            }),
        });
    };
    use PacketDir::{Egress, Ingress};
    use QuicFrameType::{Datagram, Stream};
    // Redacted QPACK field sections on client stream zero.
    push(
        Egress,
        Stream,
        b"\x0b\x00\x17\x01\x15\x00\x00\xd4\xd7\x50\x08hysteria\x51\x05/auth",
    );
    push(
        Ingress,
        Stream,
        b"\x0b\x00\x1d\x01\x1b\x00\x00\x5f\x09\x03233\x27\x05hysteria-udp\x04true",
    );
    match operation {
        "hy2_tcp_relay" => {
            push(Egress, Stream, b"\x0a\x04\x0c\x44\x01\x08x.test:1\x00");
            push(Ingress, Stream, b"\x0a\x04\x03\x00\x00\x00");
        }
        "hy2_udp_relay" => {
            for dir in [Egress, Ingress] {
                push(
                    dir,
                    Datagram,
                    b"\x31\x12\x00\x00\x00\x07\x00\x00\x00\x01\x08x.test:1X",
                );
            }
        }
        _ => {}
    }
    facts
}
