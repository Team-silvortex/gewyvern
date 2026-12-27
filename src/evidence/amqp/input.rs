//! Ordered, independently decoded AMQP 0-9-1 metadata. A Basic.Publish
//! method does not itself carry a publisher sequence number.
use gewyvern_evidence::framed::{MAX_CONNECTIONS, MAX_EVENTS};
use gewyvern_evidence::observations::{named, object, present};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::fmt;

pub(super) type Trace = gewyvern_evidence::framed::Events<Marker>;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub channel: u16,
    #[serde(default)]
    pub epoch: u32,
    #[serde(deserialize_with = "object")]
    pub frame: Frame,
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialOrd, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub connection_index: usize,
    pub event_index: usize,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub struct Tag(pub u64);

impl Serialize for Tag {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Tag {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct DeliveryTag;
        impl de::Visitor<'_> for DeliveryTag {
            type Value = Tag;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an unsigned AMQP delivery tag or canonical decimal string")
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<Tag, E> {
                Ok(Tag(n))
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Tag, E> {
                if s.len() > 20
                    || (s.len() > 1 && s.starts_with('0'))
                    || !s.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(E::custom("invalid AMQP tag"));
                }
                s.parse().map(Tag).map_err(E::custom)
            }
        }
        d.deserialize_any(DeliveryTag)
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Client,
    Broker,
}

impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match String::deserialize(d)?.as_str() {
            "client" => Ok(Self::Client),
            "broker" => Ok(Self::Broker),
            _ => Err(de::Error::custom("expected AMQP sender")),
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Frame {
    BasicPublish {
        confirm_mode: bool,
        mandatory: bool,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        publish_sequence: Option<Tag>,
    },
    BasicReturn {
        reply_code: u16,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        publish_event_index: Option<usize>,
    },
    BasicConsume {
        consumer_index: u32,
        no_ack: bool,
        no_wait: bool,
    },
    BasicConsumeOk {
        consumer_index: u32,
    },
    BasicDeliver {
        consumer_index: u32,
        delivery_tag: Tag,
        redelivered: bool,
        #[serde(default, with = "named", skip_serializing_if = "Option::is_none")]
        redelivery_of: Option<Position>,
    },
    BasicAck {
        from: Side,
        delivery_tag: Tag,
        multiple: bool,
    },
    BasicNack {
        from: Side,
        delivery_tag: Tag,
        multiple: bool,
        requeue: bool,
    },
    BasicReject {
        delivery_tag: Tag,
        requeue: bool,
    },
    ChannelClose {},
}

impl Frame {
    pub(super) fn valid(self) -> bool {
        match self {
            Self::BasicPublish {
                confirm_mode,
                publish_sequence,
                ..
            } => publish_sequence.is_none_or(|t| confirm_mode && t.0 != 0),
            Self::BasicReturn {
                reply_code,
                publish_event_index,
            } => reply_code != 0 && publish_event_index.is_none_or(|i| i < MAX_EVENTS),
            Self::BasicDeliver {
                delivery_tag,
                redelivered,
                redelivery_of,
                ..
            } => {
                delivery_tag.0 != 0
                    && redelivery_of.is_none_or(|p| {
                        redelivered
                            && p.connection_index < MAX_CONNECTIONS
                            && p.event_index < MAX_EVENTS
                    })
            }
            Self::BasicAck {
                from,
                delivery_tag,
                multiple,
            }
            | Self::BasicNack {
                from,
                delivery_tag,
                multiple,
                ..
            } => delivery_tag.0 != 0 || (from == Side::Client && multiple),
            Self::BasicReject { delivery_tag, .. } => delivery_tag.0 != 0,
            Self::BasicConsume { .. } | Self::BasicConsumeOk { .. } | Self::ChannelClose {} => true,
        }
    }
}
