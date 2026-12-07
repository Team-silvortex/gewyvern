use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod udp_offload;
pub(crate) use udp_offload::groups::{GroupIssue, GroupKey, group_key, invalid_groups, same_group};
pub use udp_offload::{MAX_UDP_OFFLOAD_SEGMENTS, UdpOffloadSegment};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct FactId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct SessionId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct CpuId(pub u16);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FactEnvelope {
    pub id: FactId,
    pub ts: SystemTime,
    pub cpu: CpuId,
    pub ifindex: Option<u32>,
    pub session: SessionId,
    pub fragment_id: String,
    pub kind: FactKind,
}

pub(crate) struct FactIndex<'a> {
    facts: &'a [FactEnvelope],
    positions_by_id: Option<Vec<usize>>,
}

impl<'a> FactIndex<'a> {
    pub(crate) fn new(facts: &'a [FactEnvelope]) -> Self {
        let positions_by_id = if facts.windows(2).all(|pair| pair[0].id <= pair[1].id) {
            None
        } else {
            let mut positions = (0..facts.len()).collect::<Vec<_>>();
            positions.sort_unstable_by_key(|position| (facts[*position].id, *position));
            Some(positions)
        };
        Self {
            facts,
            positions_by_id,
        }
    }

    pub(crate) fn facts_for_ids(
        &self,
        ids: impl IntoIterator<Item = FactId>,
    ) -> Vec<&'a FactEnvelope> {
        let mut ids = ids.into_iter().collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();

        let mut positions = Vec::with_capacity(ids.len());
        match &self.positions_by_id {
            None => {
                let mut cursor = 0;
                for id in ids {
                    let start = cursor + self.facts[cursor..].partition_point(|fact| fact.id < id);
                    let end = start + self.facts[start..].partition_point(|fact| fact.id <= id);
                    positions.extend(start..end);
                    cursor = end;
                }
            }
            Some(positions_by_id) => {
                let mut cursor = 0;
                for id in ids {
                    let start = cursor
                        + positions_by_id[cursor..]
                            .partition_point(|position| self.facts[*position].id < id);
                    let end = start
                        + positions_by_id[start..]
                            .partition_point(|position| self.facts[*position].id <= id);
                    positions.extend_from_slice(&positions_by_id[start..end]);
                    cursor = end;
                }
                positions.sort_unstable();
            }
        }

        positions
            .into_iter()
            .map(|position| &self.facts[position])
            .collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FactKind {
    TcpState(TcpStateFact),
    PacketMeta(PacketMetaFact),
    QuicMeta(QuicMetaFact),
    RouteDecision(RouteDecisionFact),
    SockLineage(SockLineageFact),
    DropAction(DropActionFact),
    AttachScope(AttachScopeFact),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum FactKindTag {
    TcpState,
    PacketMeta,
    QuicMeta,
    RouteDecision,
    SockLineage,
    DropAction,
    AttachScope,
}

impl FactKind {
    pub fn tag(&self) -> FactKindTag {
        match self {
            Self::TcpState(_) => FactKindTag::TcpState,
            Self::PacketMeta(_) => FactKindTag::PacketMeta,
            Self::QuicMeta(_) => FactKindTag::QuicMeta,
            Self::RouteDecision(_) => FactKindTag::RouteDecision,
            Self::SockLineage(_) => FactKindTag::SockLineage,
            Self::DropAction(_) => FactKindTag::DropAction,
            Self::AttachScope(_) => FactKindTag::AttachScope,
        }
    }
}

impl fmt::Display for FactKindTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = match self {
            Self::TcpState => "tcp_state",
            Self::PacketMeta => "packet_meta",
            Self::QuicMeta => "quic_meta",
            Self::RouteDecision => "route_decision",
            Self::SockLineage => "sock_lineage",
            Self::DropAction => "drop_action",
            Self::AttachScope => "attach_scope",
        };
        f.write_str(value)
    }
}

impl FactKindTag {
    // Retained as an Option-returning compatibility API for existing callers.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "tcp_state" => Some(Self::TcpState),
            "packet_meta" => Some(Self::PacketMeta),
            "quic_meta" => Some(Self::QuicMeta),
            "route_decision" => Some(Self::RouteDecision),
            "sock_lineage" => Some(Self::SockLineage),
            "drop_action" => Some(Self::DropAction),
            "attach_scope" => Some(Self::AttachScope),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TcpStateFact {
    pub netns: u32,
    pub sk_cookie: u64,
    pub saddr: [u8; 16],
    pub daddr: [u8; 16],
    pub sport: u16,
    pub dport: u16,
    pub family: u8,
    pub old: u8,
    pub new: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PacketMetaFact {
    /// Present only for an explicitly normalized aggregate observation.
    pub udp_offload: Option<UdpOffloadSegment>,
    /// Capture-local opaque client address/scope tag for direct DHCPv6 on 546/547.
    pub dhcpv6_endpoint: Option<u64>,
    pub netns: u32,
    pub sk_cookie: Option<u64>,
    pub dir: PacketDir,
    pub local_port: Option<u16>,
    pub remote_port: Option<u16>,
    pub payload_byte0: Option<u8>,
    pub payload_byte1: Option<u8>,
    pub payload_prefix2: Option<u16>,
    pub payload_prefix4: Option<u32>,
    pub payload_byte4: Option<u8>,
    pub payload_byte5: Option<u8>,
    pub payload_byte9: Option<u8>,
    pub payload_byte10: Option<u8>,
    pub payload_byte13: Option<u8>,
    pub payload_bytes: BTreeMap<u16, u8>,
    pub l3_proto: u16,
    pub l4_proto: u8,
    pub tot_len: u32,
    pub tcp_flags: u16,
    pub seq: Option<u32>,
    pub ack: Option<u32>,
    pub window: Option<u16>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuicPacketType {
    Initial,
    ZeroRtt,
    Handshake,
    Retry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuicFrameType {
    Crypto,
    Ack,
    Stream,
    Datagram,
    ConnectionClose,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuicMetaFact {
    pub netns: u32,
    pub sk_cookie: Option<u64>,
    pub dir: PacketDir,
    pub local_port: Option<u16>,
    pub remote_port: Option<u16>,
    pub long_header: bool,
    pub packet_type: Option<QuicPacketType>,
    pub frame_types: Vec<QuicFrameType>,
    pub payload_bytes: BTreeMap<u16, u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PacketDir {
    Ingress,
    Egress,
}

impl PacketDir {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ingress => "ingress",
            Self::Egress => "egress",
        }
    }

    pub fn as_flow_str(&self) -> &'static str {
        match self {
            Self::Ingress => "remote_to_local",
            Self::Egress => "local_to_remote",
        }
    }

    // Retained as an Option-returning compatibility API for existing callers.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "ingress" | "remote_to_local" => Some(Self::Ingress),
            "egress" | "local_to_remote" => Some(Self::Egress),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RouteDecisionFact {
    pub netns: u32,
    pub sk_cookie: Option<u64>,
    pub fib_table: Option<u32>,
    pub oif: u32,
    pub gw: Option<[u8; 16]>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SockLineageFact {
    pub netns: u32,
    pub sk_cookie: u64,
    pub pid: u32,
    pub tid: u32,
    pub cgroup_id: u64,
    pub comm: [u8; 16],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DropActionFact {
    pub flow: u64,
    pub reason_id: u64,
    pub packet_fact: FactId,
    pub verdict: DropVerdict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DropVerdict {
    Applied,
    Refused,
}

impl DropVerdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Refused => "refused",
        }
    }

    // Retained as an Option-returning compatibility API for existing callers.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "applied" => Some(Self::Applied),
            "refused" => Some(Self::Refused),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachScopeFact {
    pub scope_hash: u64,
    pub complete: bool,
}

pub fn system_time_to_millis(ts: SystemTime) -> u64 {
    ts.duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as u64
}

pub fn millis_to_system_time(ms: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fact_index_selects_duplicate_ids_in_original_input_order() {
        let facts = vec![
            indexed_fact(3, 30),
            indexed_fact(1, 10),
            indexed_fact(3, 31),
            indexed_fact(2, 20),
        ];
        let index = FactIndex::new(&facts);

        let selected = index
            .facts_for_ids([FactId(3), FactId(1), FactId(3)])
            .into_iter()
            .map(|fact| match &fact.kind {
                FactKind::AttachScope(scope) => scope.scope_hash,
                _ => unreachable!(),
            })
            .collect::<Vec<_>>();

        assert_eq!(selected, vec![30, 10, 31]);
    }

    fn indexed_fact(id: u64, marker: u64) -> FactEnvelope {
        FactEnvelope {
            id: FactId(id),
            ts: UNIX_EPOCH,
            cpu: CpuId(0),
            ifindex: None,
            session: SessionId(1),
            fragment_id: "index_test".into(),
            kind: FactKind::AttachScope(AttachScopeFact {
                scope_hash: marker,
                complete: true,
            }),
        }
    }
}
