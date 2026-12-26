//! Sanitized MQTT 3.1.1 frame fields. No client identity, topic or payload.
use super::super::tcp::present;
use serde::{Deserialize, Deserializer, Serialize, de};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Client,
    Broker,
}

// A JSON unit-variant object must not stand in for the trace's string tag.
impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(transparent)]
        struct Name<'a>(#[serde(borrow)] std::borrow::Cow<'a, str>);
        let Name(name) = Name::deserialize(d)?;
        match name.as_ref() {
            "client" => Ok(Self::Client),
            "broker" => Ok(Self::Broker),
            _ => Err(de::Error::custom("expected MQTT sender")),
        }
    }
}

impl Side {
    pub(super) fn peer(self) -> Self {
        match self {
            Self::Client => Self::Broker,
            Self::Broker => Self::Client,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Frame {
    Connack {
        return_code: u8,
        session_present: bool,
    },
    Publish {
        qos: u8,
        dup: bool,
        retain: bool,
        packet_id: Option<u16>,
        payload_bytes: u32,
    },
    Puback {
        packet_id: u16,
    },
    Pubrec {
        packet_id: u16,
    },
    Pubrel {
        packet_id: u16,
    },
    Pubcomp {
        packet_id: u16,
    },
    Suback {
        packet_id: u16,
        codes: Vec<u8>,
    },
    Unsuback {
        packet_id: u16,
    },
    Pingresp {},
}

// Decode in one pass regardless of tag position. An internally tagged
// enum buffers every field, including arrays, before applying frame limits.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields<'a> {
    #[serde(rename = "type", borrow)]
    kind: std::borrow::Cow<'a, str>,
    #[serde(default, deserialize_with = "present")]
    return_code: Option<u8>,
    #[serde(default, deserialize_with = "present")]
    session_present: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    qos: Option<u8>,
    #[serde(default, deserialize_with = "present")]
    dup: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    retain: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    payload_bytes: Option<u32>,
    // A missing ID and a QoS 0 PUBLISH's explicit null are distinct.
    #[serde(default, deserialize_with = "present")]
    packet_id: Option<Option<u16>>,
    #[serde(default, deserialize_with = "suback_codes")]
    codes: Option<Vec<u8>>,
}

impl Fields<'_> {
    fn frame(self) -> Option<Frame> {
        let session = (self.return_code, self.session_present);
        let publish = (self.qos, self.dup, self.retain, self.payload_bytes);
        let kind = self.kind.as_ref();
        match (session, publish) {
            ((Some(return_code), Some(session_present)), (None, None, None, None))
                if kind == "connack" && self.packet_id.is_none() && self.codes.is_none() =>
            {
                Some(Frame::Connack {
                    return_code,
                    session_present,
                })
            }
            ((None, None), (Some(qos), Some(dup), Some(retain), Some(payload_bytes)))
                if kind == "publish" && self.codes.is_none() =>
            {
                Some(Frame::Publish {
                    qos,
                    dup,
                    retain,
                    packet_id: self.packet_id?,
                    payload_bytes,
                })
            }
            ((None, None), (None, None, None, None)) => match (kind, self.packet_id, self.codes) {
                ("pingresp", None, None) => Some(Frame::Pingresp {}),
                ("suback", Some(Some(packet_id)), Some(codes)) => {
                    Some(Frame::Suback { packet_id, codes })
                }
                (_, Some(Some(packet_id)), None) => Some(match kind {
                    "puback" => Frame::Puback { packet_id },
                    "pubrec" => Frame::Pubrec { packet_id },
                    "pubrel" => Frame::Pubrel { packet_id },
                    "pubcomp" => Frame::Pubcomp { packet_id },
                    "unsuback" => Frame::Unsuback { packet_id },
                    _ => return None,
                }),
                _ => None,
            },
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Frame {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Fields::deserialize(d)?
            .frame()
            .ok_or_else(|| de::Error::custom("invalid MQTT frame fields"))
    }
}

fn suback_codes<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
    struct Codes;
    impl<'de> de::Visitor<'de> for Codes {
        type Value = Vec<u8>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("one to eight SUBACK codes")
        }

        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
            let mut codes = Vec::with_capacity(8);
            while let Some(code) = seq.next_element()? {
                if codes.len() == 8 {
                    return Err(de::Error::custom("SUBACK code limit exceeded"));
                }
                codes.push(code);
            }
            Ok(codes)
        }
    }
    d.deserialize_seq(Codes).map(Some)
}

impl Frame {
    pub(super) fn valid(&self, from: Side) -> bool {
        match self {
            Self::Connack {
                return_code,
                session_present,
            } => {
                from == Side::Broker && *return_code <= 5 && (*return_code == 0 || !session_present)
            }
            Self::Publish {
                qos,
                dup,
                packet_id,
                payload_bytes,
                ..
            } => {
                // Remaining Length includes a two-byte length, at least one
                // topic byte, and the packet ID for QoS 1/2.
                let overhead = if *qos == 0 { 3 } else { 5 };
                *payload_bytes <= 1024 * 1024 - overhead
                    && match qos {
                        0 => !dup && packet_id.is_none(),
                        1 | 2 => packet_id.is_some_and(|id| id != 0),
                        _ => false,
                    }
            }
            Self::Puback { packet_id }
            | Self::Pubrec { packet_id }
            | Self::Pubrel { packet_id }
            | Self::Pubcomp { packet_id } => *packet_id != 0,
            Self::Suback { packet_id, codes } => {
                from == Side::Broker
                    && *packet_id != 0
                    && !codes.is_empty()
                    && codes.iter().all(|code| matches!(code, 0..=2 | 128))
            }
            Self::Unsuback { packet_id } => from == Side::Broker && *packet_id != 0,
            Self::Pingresp {} => from == Side::Broker,
        }
    }
}
