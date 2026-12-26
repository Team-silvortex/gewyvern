use super::super::tcp::{named, present};
use super::InputError;
use crate::export::observations::{bounded, object};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;
use std::fmt;

// Preserve the original source bytes (including duplicate keys) for the
// protocol's own decoder. The envelope never interprets raw telemetry.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace<'a> {
    pub kind: String,
    pub schema_version: u8,
    #[serde(borrow)]
    pub source: &'a RawValue,
    #[serde(deserialize_with = "bounded::<_, _, 8192>")]
    pub requests: Vec<Start>,
    #[serde(deserialize_with = "bounded::<_, _, 8192>")]
    pub responses: Vec<Reply>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Traces,
    Metrics,
    Logs,
}

impl Signal {
    pub fn unit(self) -> &'static str {
        match self {
            Self::Traces => "spans",
            Self::Metrics => "data points",
            Self::Logs => "log records",
        }
    }
}

impl<'de> Deserialize<'de> for Signal {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match String::deserialize(d)?.as_str() {
            "traces" => Ok(Self::Traces),
            "metrics" => Ok(Self::Metrics),
            "logs" => Ok(Self::Logs),
            _ => Err(de::Error::custom("expected OTLP signal")),
        }
    }
}

// OTLP counters are nonnegative int64. Even the largest window of such
// counters fits in u128. Serialize counts as decimal strings throughout.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, PartialOrd)]
pub struct Items(pub u128);

impl Serialize for Items {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Items {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Count;
        impl Visitor<'_> for Count {
            type Value = Items;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a nonnegative int64 count")
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<Items, E> {
                if n > i64::MAX as u64 {
                    return Err(E::custom("count exceeds int64"));
                }
                Ok(Items(u128::from(n)))
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Items, E> {
                if s.len() > 19
                    || (s.len() > 1 && s.starts_with('0'))
                    || !s.bytes().all(|c| c.is_ascii_digit())
                {
                    return Err(E::custom("invalid decimal count"));
                }
                self.visit_u64(s.parse().map_err(E::custom)?)
            }
        }
        d.deserialize_any(Count)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(untagged, deny_unknown_fields)]
pub enum Position {
    Transaction {
        connection_index: usize,
        socket_transaction_index: u64,
    },
    Stream {
        connection_index: usize,
        stream_id: u32,
        event_index: usize,
    },
}

impl Position {
    pub fn connection(self) -> usize {
        match self {
            Self::Transaction {
                connection_index, ..
            }
            | Self::Stream {
                connection_index, ..
            } => connection_index,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    #[serde(deserialize_with = "object")]
    pub at: Position,
    pub signal: Signal,
    #[serde(default, deserialize_with = "present")]
    pub sent_items: Option<Items>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    #[serde(deserialize_with = "object")]
    pub at: Position,
    pub signal: Signal,
    #[serde(default, deserialize_with = "named")]
    pub partial_success: Option<PartialSuccess>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PartialSuccess {
    #[serde(default, deserialize_with = "present")]
    rejected_spans: Option<Items>,
    #[serde(default, deserialize_with = "present")]
    rejected_data_points: Option<Items>,
    #[serde(default, deserialize_with = "present")]
    rejected_log_records: Option<Items>,
    #[serde(default)]
    pub message_present: bool,
}

impl Reply {
    pub fn rejected(&self, i: usize) -> Result<Items, InputError> {
        let Some(p) = &self.partial_success else {
            return Ok(Items(0));
        };
        let mut count = Items(0);
        for (signal, value) in [
            (Signal::Traces, p.rejected_spans),
            (Signal::Metrics, p.rejected_data_points),
            (Signal::Logs, p.rejected_log_records),
        ] {
            if let Some(n) = value {
                if self.signal != signal {
                    return Err(InputError::InvalidResponse(i));
                }
                count = n;
            }
        }
        Ok(count)
    }
}
