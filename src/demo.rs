//! Synthetic inputs shared by the command-line demo and offline replay hosts.
use crate::ledger::{
    CpuId, FactEnvelope, FactId, FactKind, PacketDir, PacketMetaFact, RouteDecisionFact, SessionId,
    TcpStateFact,
};
use std::time::{Duration, SystemTime};

pub fn route_fact(
    id: u64,
    ts: SystemTime,
    cookie: u64,
    oif: u32,
    session: SessionId,
) -> FactEnvelope {
    FactEnvelope {
        id: FactId(id),
        ts,
        cpu: CpuId(1),
        ifindex: Some(oif),
        session,
        fragment_id: "route_meta_fragment".into(),
        kind: FactKind::RouteDecision(RouteDecisionFact {
            netns: 1,
            sk_cookie: Some(cookie),
            fib_table: Some(254),
            oif,
            gw: None,
        }),
    }
}

pub fn tcp_packet_facts(base: SystemTime, tcp_demo_dport: u16) -> Vec<FactEnvelope> {
    vec![
        FactEnvelope {
            id: FactId(1),
            ts: base,
            cpu: CpuId(0),
            ifindex: Some(2),
            session: SessionId(1),
            fragment_id: "tcp_state_fragment".into(),
            kind: FactKind::TcpState(TcpStateFact {
                netns: 1,
                sk_cookie: 42,
                saddr: [0; 16],
                daddr: [0; 16],
                sport: 42310,
                dport: tcp_demo_dport,
                family: 2,
                old: 1,
                new: 2,
            }),
        },
        FactEnvelope {
            id: FactId(2),
            ts: base + Duration::from_millis(10),
            cpu: CpuId(0),
            ifindex: Some(2),
            session: SessionId(1),
            fragment_id: "tcp_packet_meta_fragment".into(),
            kind: FactKind::PacketMeta(PacketMetaFact {
                udp_offload: None,
                dhcpv6_endpoint: None,
                netns: 1,
                sk_cookie: Some(42),
                dir: PacketDir::Egress,
                local_port: None,
                remote_port: None,
                payload_byte0: None,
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
                l4_proto: 6,
                tot_len: 60,
                tcp_flags: 0x02,
                seq: Some(1),
                ack: None,
                window: Some(65535),
            }),
        },
        route_fact(3, base + Duration::from_millis(20), 42, 2, SessionId(1)),
    ]
}
