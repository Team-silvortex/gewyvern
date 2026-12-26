//! Validate the capture's FIFO join against the SETTINGS at each promise,
//! not against the last acknowledged value at the end of the capture.
use super::super::tcp::present;
use super::Frame;
use crate::export::observations::bounded;
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub round: u8,
    #[serde(deserialize_with = "Option::deserialize")]
    pub enable_push: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Promise {
    pub parent_stream_id: u32,
    pub promised_stream_id: u32,
    pub acknowledged_round: u8,
    pub evidence: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", try_from = "Join")]
pub enum PushSettings {
    Unavailable {},
    UnmatchedAck {},
    InvalidMapRecord {},
    Framed {
        client_frames: Vec<Setting>,
        acks_received: u8,
        pending_frames: u8,
        advertised_enabled: bool,
        acknowledged_enabled: bool,
        promises: Vec<Promise>,
    },
}

// Apply the two independent array limits even when "status" comes last.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    status: String,
    #[serde(default, deserialize_with = "rows::<_, _, 16>")]
    client_frames: Option<Vec<Setting>>,
    #[serde(default, deserialize_with = "present")]
    acks_received: Option<u8>,
    #[serde(default, deserialize_with = "present")]
    pending_frames: Option<u8>,
    #[serde(default, deserialize_with = "present")]
    advertised_enabled: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    acknowledged_enabled: Option<bool>,
    #[serde(default, deserialize_with = "rows::<_, _, 24>")]
    promises: Option<Vec<Promise>>,
}

fn rows<'de, D: Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
    d: D,
) -> Result<Option<Vec<T>>, D::Error> {
    bounded::<_, _, N>(d).map(Some)
}

impl TryFrom<Join> for PushSettings {
    type Error = &'static str;

    fn try_from(join: Join) -> Result<Self, Self::Error> {
        let counts = (join.acks_received, join.pending_frames);
        let states = (join.advertised_enabled, join.acknowledged_enabled);
        match (
            join.status.as_str(),
            join.client_frames,
            counts,
            states,
            join.promises,
        ) {
            (
                "framed",
                Some(client_frames),
                (Some(acks_received), Some(pending_frames)),
                (Some(advertised_enabled), Some(acknowledged_enabled)),
                Some(promises),
            ) => Ok(Self::Framed {
                client_frames,
                acks_received,
                pending_frames,
                advertised_enabled,
                acknowledged_enabled,
                promises,
            }),
            (status, None, (None, None), (None, None), None) => match status {
                "unavailable" => Ok(Self::Unavailable {}),
                "unmatched_ack" => Ok(Self::UnmatchedAck {}),
                "invalid_map_record" => Ok(Self::InvalidMapRecord {}),
                _ => Err("invalid HTTP/2 push status"),
            },
            _ => Err("invalid HTTP/2 push fields"),
        }
    }
}

impl PushSettings {
    pub(super) fn framed(&self) -> bool {
        matches!(self, Self::Framed { .. })
    }

    pub(super) fn valid(&self, events: &[Frame], paired: bool) -> bool {
        let Self::Framed {
            client_frames,
            acks_received,
            pending_frames,
            advertised_enabled,
            acknowledged_enabled,
            promises,
        } = self
        else {
            return paired != matches!(self, Self::Unavailable {});
        };
        if !paired
            || client_frames.is_empty()
            || usize::from(*acks_received) + usize::from(*pending_frames) != client_frames.len()
        {
            return false;
        }
        let mut states = [None; 17];
        for (i, frame) in client_frames.iter().enumerate() {
            if usize::from(frame.round) != i + 1 {
                return false;
            }
            states[i + 1] = frame.enable_push.or(states[i]);
        }
        if *advertised_enabled != states[client_frames.len()].unwrap_or(true)
            || *acknowledged_enabled != states[usize::from(*acks_received)].unwrap_or(true)
        {
            return false;
        }
        let mut seen = promises.iter();
        let mut previous = 0;
        for event in events {
            if let Frame::PushPromise {
                parent_stream_id,
                promised_stream_id,
            } = event
            {
                let Some(p) = seen.next() else { return false };
                let round = p.acknowledged_round;
                if p.parent_stream_id != *parent_stream_id
                    || p.promised_stream_id != *promised_stream_id
                    || round < previous
                    || round > *acks_received
                {
                    return false;
                }
                previous = round;
                let expected = match states[usize::from(round)] {
                    Some(false) => "acknowledged_disabled",
                    Some(true) => "acknowledged_enabled",
                    None => "default_enabled",
                };
                if p.evidence != expected {
                    return false;
                }
            }
        }
        seen.next().is_none()
    }
}
