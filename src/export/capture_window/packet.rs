//! Strict wire types for the current producer. Legacy fact import permits
//! aliases and narrowing casts, which must not silently repair saved evidence.
use super::{MAX_FACTS, object};
use crate::export::observations::bounded_map;
use crate::ledger::{
    CpuId, FactEnvelope, FactId, FactKind, PacketDir, PacketMetaFact, SessionId, UdpOffloadSegment,
    millis_to_system_time,
};
use crate::packet_capture::MAX_UDP_CAPTURE_PREFIX;
use gewyvern_capture_contract::saved::MAX_TIMESTAMP_MS;
use serde::{Deserialize, Deserializer, de};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedFact<'a> {
    id: i64,
    ts_ms: u64,
    cpu: u16,
    ifindex: u32,
    session: i64,
    fragment_id: &'a str,
    #[serde(borrow, deserialize_with = "object")]
    kind: Packet<'a>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet<'a> {
    tag: &'a str,
    dir: &'a str,
    netns: u32,
    sk_cookie: i64,
    local_port: u16,
    remote_port: u16,
    l3_proto: u16,
    l4_proto: u8,
    tot_len: u32,
    tcp_flags: u16,
    #[serde(rename = "seq")]
    _seq: (),
    #[serde(rename = "ack")]
    _ack: (),
    #[serde(rename = "window")]
    _window: (),
    // These fields are nullable, not optional. The producer emits them even
    // when the captured prefix is too short to supply a particular byte.
    #[serde(deserialize_with = "Option::deserialize")]
    payload_byte0: Option<u8>,
    #[serde(deserialize_with = "Option::deserialize")]
    payload_byte1: Option<u8>,
    #[serde(deserialize_with = "Option::deserialize")]
    payload_prefix2: Option<u16>,
    #[serde(deserialize_with = "Option::deserialize")]
    payload_prefix4: Option<u32>,
    #[serde(deserialize_with = "Option::deserialize")]
    payload_byte4: Option<u8>,
    #[serde(deserialize_with = "Option::deserialize")]
    payload_byte5: Option<u8>,
    #[serde(deserialize_with = "Option::deserialize")]
    payload_byte9: Option<u8>,
    #[serde(deserialize_with = "Option::deserialize")]
    payload_byte10: Option<u8>,
    #[serde(deserialize_with = "Option::deserialize")]
    payload_byte13: Option<u8>,
    #[serde(deserialize_with = "prefix")]
    payload_bytes: Vec<u8>,
    #[serde(default, deserialize_with = "segment")]
    udp_offload: Option<UdpOffloadSegment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Byte {
    offset: u16,
    value: u8,
}

fn prefix<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    bounded_map::<_, Byte, _, MAX_UDP_CAPTURE_PREFIX>(d, |index, byte| {
        (usize::from(byte.offset) == index).then_some(byte.value)
    })
}

#[derive(Deserialize)]
#[serde(remote = "UdpOffloadSegment", deny_unknown_fields)]
struct Segment {
    #[serde(deserialize_with = "aggregate_id")]
    aggregate_id: u64,
    aggregate_payload_len: u32,
    segment_size: u16,
    segment_index: u16,
    segment_count: u16,
    ip_header_len: u8,
}

fn aggregate_id<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let raw = <&str>::deserialize(d)?;
    let id = raw.parse::<u64>().map_err(de::Error::custom)?;
    if id == 0 || raw != id.to_string() {
        return Err(de::Error::custom("invalid aggregate identity"));
    }
    Ok(id)
}

fn segment<'de, D: Deserializer<'de>>(d: D) -> Result<Option<UdpOffloadSegment>, D::Error> {
    #[derive(Deserialize)]
    #[serde(transparent)]
    struct Origin(#[serde(with = "Segment")] UdpOffloadSegment);
    object(d).map(|Origin(segment)| Some(segment))
}

impl SavedFact<'_> {
    fn into_fact(self) -> Option<FactEnvelope> {
        let p = self.kind;
        match (p.tag, p.udp_offload) {
            ("packet_meta", None) | ("packet_meta_udp_segment_v1", Some(_)) => (),
            _ => return None,
        }
        let dir = PacketDir::from_str(p.dir)?;
        let ip_size = match p.l3_proto {
            0x0800 if p.tot_len <= 65_535 => 20,
            0x86dd if p.tot_len <= 65_575 => 40,
            _ => return None,
        };
        let n = p.payload_bytes.len();
        if self.fragment_id != "udp_packet_meta_fragment"
            || self.id <= 0
            || self.session <= 0
            || self.ts_ms > MAX_TIMESTAMP_MS
            || dir.as_str() != p.dir
            || p.l4_proto != 17
            || p.netns == 0
            || p.sk_cookie == 0
            || p.local_port == 0
            || p.remote_port == 0
            || p.tcp_flags != 0
            || p.tot_len < ip_size + 8 + n as u32
        {
            return None;
        }
        let packet = PacketMetaFact {
            dir,
            netns: p.netns,
            // The existing producer writes socket cookies as signed JSON integers.
            sk_cookie: Some(p.sk_cookie as u64),
            local_port: Some(p.local_port),
            remote_port: Some(p.remote_port),
            l3_proto: p.l3_proto,
            l4_proto: p.l4_proto,
            tot_len: p.tot_len,
            tcp_flags: p.tcp_flags,
            seq: None,
            ack: None,
            window: None,
            dhcpv6_endpoint: None,
            udp_offload: p.udp_offload,
            payload_byte0: p.payload_byte0,
            payload_byte1: p.payload_byte1,
            payload_prefix2: p.payload_prefix2,
            payload_prefix4: p.payload_prefix4,
            payload_byte4: p.payload_byte4,
            payload_byte5: p.payload_byte5,
            payload_byte9: p.payload_byte9,
            payload_byte10: p.payload_byte10,
            payload_byte13: p.payload_byte13,
            payload_bytes: p
                .payload_bytes
                .into_iter()
                .enumerate()
                .map(|(i, value)| (i as u16, value))
                .collect(),
        };
        if !packet.prefix_fields_agree() {
            return None;
        }
        Some(FactEnvelope {
            id: FactId(self.id as u64),
            ts: millis_to_system_time(self.ts_ms),
            cpu: CpuId(self.cpu),
            ifindex: Some(self.ifindex),
            session: SessionId(self.session as u64),
            fragment_id: self.fragment_id.to_owned(),
            kind: FactKind::PacketMeta(packet),
        })
    }
}

pub(super) fn decode<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<FactEnvelope>, D::Error> {
    bounded_map::<_, SavedFact<'_>, _, MAX_FACTS>(d, |_, record| record.into_fact())
}
