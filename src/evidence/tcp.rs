//! Shared constraints of the saved TCP observer maps, independent of the
//! protocol-specific interpretation of a row.
use crate::export::observations::{Object, bounded, object};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use std::collections::BTreeSet;

#[derive(Debug, Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Counters {
    pub unanchored_payload_packets: u64,
    pub missing_cookie: u64,
    pub admission_failures: u64,
    pub invalid_packets: u64,
}

pub(super) const MAP_CAPACITY: usize = 64;
pub(super) const INGRESS: &str = "ipv4_loopback_client_ingress";
pub(super) const BIDIRECTIONAL: &str = "ipv4_loopback_client_bidirectional";

#[derive(Deserialize)]
#[serde(bound(deserialize = "Row: Deserialize<'de>"))]
pub(super) struct Input<Row> {
    schema_version: u8,
    pub kind: String,
    pub scope: String,
    pub cgroup: String,
    pub remote_tcp_port: u16,
    pub incomplete: bool,
    #[serde(deserialize_with = "object")]
    pub counters: Counters,
    // The union of the two 64-entry maps may have 128 one-sided rows.
    #[serde(deserialize_with = "bounded::<_, _, 128>")]
    pub connections: Vec<Row>,
}

impl<Row: DeserializeOwned> Input<Row> {
    pub fn decode(text: &str) -> Option<Self> {
        let Object(input) = serde_json::from_str::<Object<Self>>(text).ok()?;
        (input.schema_version == 1
            && input.remote_tcp_port != 0
            && (input.scope == BIDIRECTIONAL
                || (input.scope == INGRESS && input.connections.len() <= MAP_CAPACITY)))
            .then_some(input)
    }
}

// Optional fields may be absent. If present they must have the specified
// value or object shape rather than a positional record or an implicit null.
pub(super) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

pub(super) fn named<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    object(d).map(Some)
}

#[derive(Default)]
pub(super) struct Sockets(BTreeSet<u64>);

impl Sockets {
    pub(super) fn register(&mut self, cookie: &str, port: u16) -> Option<u64> {
        let id = cookie.parse::<u64>().ok()?;
        (port != 0 && id != 0 && id.to_string() == cookie && self.0.insert(id)).then_some(id)
    }
}
