//! A decoded Produce observation, not a wire decoder. Each request entry
//! describes one batch for one redacted topic and partition.
use super::super::tcp::{named, present};
use crate::export::observations::bounded;
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    pub events: Vec<Frame>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Eq, PartialEq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub connection_index: usize,
    pub event_index: usize,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub topic_index: u32,
    pub partition: u32,
    pub record_count: u32,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    pub retry_of: Option<Position>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub topic_index: u32,
    pub partition: u32,
    pub error_code: i16,
    #[serde(
        default,
        deserialize_with = "present",
        serialize_with = "offset",
        skip_serializing_if = "Option::is_none"
    )]
    pub base_offset: Option<i64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub record_error_count: Option<u32>,
}

fn offset<S: Serializer>(value: &Option<i64>, s: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(n) => s.collect_str(n),
        None => s.serialize_none(),
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Frame {
    ProduceRequest {
        correlation_id: i32,
        acks: i16,
        #[serde(deserialize_with = "bounded::<_, _, 64>")]
        partitions: Vec<Batch>,
    },
    ProduceResponse {
        correlation_id: i32,
        #[serde(deserialize_with = "bounded::<_, _, 64>")]
        partitions: Vec<Reply>,
    },
    ClientTimeout {
        correlation_id: i32,
        request_event_index: usize,
    },
}

impl Frame {
    pub(super) fn valid(&self) -> bool {
        let mut keys = BTreeSet::new();
        let mut unique = |t: u32, p: u32| i32::try_from(p).is_ok() && keys.insert((t, p));
        match self {
            Self::ProduceRequest {
                acks, partitions, ..
            } => {
                matches!(acks, -1..=1)
                    && !partitions.is_empty()
                    && partitions.iter().all(|b| {
                        unique(b.topic_index, b.partition)
                            && b.record_count > 0
                            && i32::try_from(b.record_count).is_ok()
                            && b.retry_of
                                .is_none_or(|p| p.connection_index < 64 && p.event_index < 256)
                    })
            }
            Self::ProduceResponse { partitions, .. } => partitions.iter().all(|p| {
                unique(p.topic_index, p.partition)
                    && p.base_offset.is_none_or(|o| o >= -1)
                    && p.record_error_count
                        .is_none_or(|n| i32::try_from(n).is_ok() && (n == 0 || p.error_code != 0))
            }),
            Self::ClientTimeout {
                request_event_index,
                ..
            } => *request_event_index < 256,
        }
    }
}
