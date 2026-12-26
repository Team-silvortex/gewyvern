//! Sanitized MQTT 3.1.1 frame fields. No client identity, topic or payload.
use super::super::machine;
use super::policy::Stage;
use super::{Counts, Policy};
use crate::export::observations::{present, present_values};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(field_identifier, rename_all = "lowercase")]
pub enum Side {
    Client,
    Broker,
}

impl Serialize for Side {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match self {
            Self::Client => "client",
            Self::Broker => "broker",
        })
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

machine::events! {
    pub enum Frame => Stage {
        Connack { return_code: u8, session_present: bool },
        Publish {
            qos: u8, dup: bool, retain: bool,
            packet_id: Option<u16>, payload_bytes: u32,
        },
        Puback { packet_id: u16 = non_null },
        Pubrec { packet_id: u16 = non_null },
        Pubrel { packet_id: u16 = non_null },
        Pubcomp { packet_id: u16 = non_null },
        Suback { packet_id: u16 = non_null, codes: Vec<u8> },
        Unsuback { packet_id: u16 = non_null },
        Pingresp {},
    }
    internal { Session, Control, Finish, Summary }
    fields {
        return_code: u8 => "present::deserialize",
        session_present: bool => "present::deserialize",
        qos: u8 => "present::deserialize",
        dup: bool => "present::deserialize",
        retain: bool => "present::deserialize",
        payload_bytes: u32 => "present::deserialize",
        // PUBLISH requires the field, but QoS 0 encodes an explicit null.
        packet_id: Option<u16> => "present::deserialize",
        codes: Vec<u8> => "present_values::<_, _, 8>",
    }
}

impl Frame {
    // Validate the saved shape before adding any observation. Only metadata
    // with a variable weight or bucket is accumulated in Rust.
    pub(super) fn record(&self, from: Side, totals: &mut Counts, policy: &Policy) -> Option<()> {
        let broker = from == Side::Broker;
        let mut observation = policy.command(self.stage());
        match *self {
            Self::Connack {
                return_code,
                session_present,
            } => {
                (broker && return_code <= 5 && (return_code == 0 || !session_present))
                    .then_some(())?;
                totals.session_present += usize::from(session_present);
                if return_code != 0 {
                    *totals.refusals_by_code.entry(return_code).or_default() += 1;
                }
                observation = policy.raw(self.stage(), Some(return_code.into()));
            }
            Self::Publish {
                qos,
                dup,
                retain,
                packet_id,
                payload_bytes,
            } => {
                // Remaining Length also includes the topic prefix, at least
                // one topic byte and (for QoS 1/2) the packet ID.
                let overhead = match (qos, packet_id) {
                    (0, None) if !dup => 3,
                    (1 | 2, Some(1..)) => 5,
                    _ => return None,
                };
                (payload_bytes <= 1024 * 1024 - overhead).then_some(())?;
                totals.publishes_by_qos[qos as usize] += 1;
                totals.dup_publishes += usize::from(dup);
                totals.retained_publishes += usize::from(retain);
                totals.publish_payload_bytes += u64::from(payload_bytes);
            }
            Self::Puback { packet_id }
            | Self::Pubrec { packet_id }
            | Self::Pubrel { packet_id }
            | Self::Pubcomp { packet_id } => {
                (packet_id != 0).then_some(())?;
            }
            Self::Suback {
                packet_id,
                ref codes,
            } => {
                (broker
                    && packet_id != 0
                    && !codes.is_empty()
                    && codes.iter().all(|code| matches!(code, 0..=2 | 128)))
                .then_some(())?;
                totals.refused_filters += codes.iter().filter(|&&c| c == 128).count();
            }
            Self::Unsuback { packet_id } => (broker && packet_id != 0).then_some(())?,
            Self::Pingresp {} => broker.then_some(())?,
        }
        totals.frames += 1;
        observation.count.increment(totals);
        Some(())
    }
}
