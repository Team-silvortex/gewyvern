use super::super::tcp::named;
use super::frame::{MAX_FRAME, MAX_ID, Wire};
use super::{Frame, Side};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod decimal {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(n: &impl std::fmt::Display, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(n)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: From<u64>>(d: D) -> Result<T, D::Error> {
        let raw = String::deserialize(d)?;
        let n = raw.parse::<u64>().map_err(serde::de::Error::custom)?;
        if n.to_string() != raw {
            return Err(serde::de::Error::custom("noncanonical octet count"));
        }
        Ok(n.into())
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Data {
    pub frames: u64,
    #[serde(with = "decimal")]
    pub data_octets: u64,
    #[serde(with = "decimal")]
    pub flow_controlled_octets: u64,
    #[serde(with = "decimal")]
    pub padding_overhead_octets: u64,
}

impl Data {
    fn add(&mut self, other: Self) {
        self.frames += other.frames;
        self.data_octets += other.data_octets;
        self.flow_controlled_octets += other.flow_controlled_octets;
        self.padding_overhead_octets += other.padding_overhead_octets;
    }

    pub(super) fn valid(self, padded: u32) -> bool {
        let n = u64::from(padded);
        (1..=u64::from(u32::MAX)).contains(&self.frames)
            && n <= self.frames
            && (n..=n * 256).contains(&self.padding_overhead_octets)
            && self.flow_controlled_octets <= self.frames * u64::from(MAX_FRAME)
            && self
                .flow_controlled_octets
                .checked_sub(self.padding_overhead_octets)
                == Some(self.data_octets)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub frames: u64,
    // One row fits in u64, but the sum across 64 sockets can exceed it.
    #[serde(with = "decimal")]
    pub increment_octets: u128,
}

impl Grant {
    fn add(&mut self, other: Self) {
        self.frames += other.frames;
        self.increment_octets += other.increment_octets;
    }

    fn valid(self) -> bool {
        let n = u128::from(self.frames);
        (1..=u64::from(u32::MAX)).contains(&self.frames)
            && (n..=n * u128::from(MAX_ID)).contains(&self.increment_octets)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Updates {
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    pub connection: Option<Grant>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    pub streams: Option<Grant>,
}

impl Updates {
    pub(super) fn valid(&self) -> bool {
        (self.connection.is_some() || self.streams.is_some())
            && self.connection.is_none_or(Grant::valid)
            && self.streams.is_none_or(Grant::valid)
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub observed_connections: usize,
    pub streams: usize,
    pub multi_stream_connections: usize,
    pub interleaved_data_connections: usize,
    pub server: Activity,
    pub client: Activity,
}

#[derive(Debug, Default, Serialize)]
pub struct Activity {
    pub events: usize,
    pub end_streams: usize,
    pub resets: usize,
    pub resets_by_code: BTreeMap<u32, usize>,
    pub goaways: usize,
    pub promises: usize,
    pub initial_window_settings: usize,
    pub data: Data,
    pub connection_grants: Grant,
    pub stream_grants: Grant,
}

impl Activity {
    fn add(&mut self, row: &Self) {
        self.events += row.events;
        self.end_streams += row.end_streams;
        self.resets += row.resets;
        for (&code, &n) in &row.resets_by_code {
            *self.resets_by_code.entry(code).or_default() += n;
        }
        self.goaways += row.goaways;
        self.promises += row.promises;
        self.initial_window_settings += row.initial_window_settings;
        self.data.add(row.data);
        self.connection_grants.add(row.connection_grants);
        self.stream_grants.add(row.stream_grants);
    }
}

#[derive(Debug, Serialize)]
pub struct Reset {
    pub event_index: usize,
    pub error_code: u32,
}

#[derive(Debug, Default, Serialize)]
pub struct StreamSide {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Data>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_to_peer: Option<Grant>,
    pub end_stream_indexes: Vec<usize>,
    pub resets: Vec<Reset>,
}

#[derive(Debug, Default, Serialize)]
pub struct Stream {
    pub stream_id: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub promised_by: Option<u32>,
    pub client: StreamSide,
    pub server: StreamSide,
}

#[derive(Default)]
pub(super) struct Lane {
    pub wire: Wire,
    pub activity: Activity,
    pub padded: u32,
    last_data: Option<u32>,
    interleaved: bool,
}

#[derive(Default)]
pub(super) struct Socket {
    pub client: Lane,
    pub server: Lane,
    streams: BTreeMap<u32, Stream>,
}

impl Socket {
    pub fn lane(&mut self, from: Side) -> &mut Lane {
        match from {
            Side::Client => &mut self.client,
            Side::Server => &mut self.server,
        }
    }

    pub fn record(&mut self, from: Side, index: usize, frame: &Frame) {
        let lane = match from {
            Side::Client => &mut self.client,
            Side::Server => &mut self.server,
        };
        let a = &mut lane.activity;
        a.events += 1;
        fn stream(rows: &mut BTreeMap<u32, Stream>, id: u32) -> &mut Stream {
            rows.entry(id).or_insert_with(|| Stream {
                stream_id: id,
                ..Stream::default()
            })
        }
        match *frame {
            Frame::Goaway { .. } => a.goaways += 1,
            Frame::SettingsInitialWindowSize { .. } => a.initial_window_settings += 1,
            Frame::WindowUpdate {
                stream_id: 0,
                increment_octets,
            } => {
                a.connection_grants.add(Grant {
                    frames: 1,
                    increment_octets: increment_octets.into(),
                });
            }
            Frame::PushPromise {
                parent_stream_id,
                promised_stream_id,
            } => {
                a.promises += 1;
                stream(&mut self.streams, parent_stream_id);
                stream(&mut self.streams, promised_stream_id).promised_by = Some(parent_stream_id);
            }
            _ => {
                let Some(id) = frame.stream_id() else { return };
                let row = stream(&mut self.streams, id);
                let side = match from {
                    Side::Server => &mut row.server,
                    Side::Client => &mut row.client,
                };
                if frame.ends() {
                    a.end_streams += 1;
                    side.end_stream_indexes.push(index);
                }
                match *frame {
                    Frame::RstStream { error_code, .. } => {
                        a.resets += 1;
                        *a.resets_by_code.entry(error_code).or_default() += 1;
                        side.resets.push(Reset {
                            event_index: index,
                            error_code,
                        });
                    }
                    Frame::Data {
                        data_octets,
                        flow_controlled_octets,
                        ..
                    } => {
                        let data = Data {
                            frames: 1,
                            data_octets: data_octets.into(),
                            flow_controlled_octets: flow_controlled_octets.into(),
                            padding_overhead_octets: (flow_controlled_octets - data_octets).into(),
                        };
                        // A, B, A within one sender's DATA subsequence, not
                        // merely two IDs on one socket or two opposite lanes.
                        lane.interleaved |= side.data.is_some() && lane.last_data != Some(id);
                        lane.last_data = Some(id);
                        lane.padded += u32::from(data.padding_overhead_octets > 0);
                        a.data.add(data);
                        side.data.get_or_insert_default().add(data);
                    }
                    Frame::WindowUpdate {
                        increment_octets, ..
                    } => {
                        let grant = Grant {
                            frames: 1,
                            increment_octets: increment_octets.into(),
                        };
                        a.stream_grants.add(grant);
                        side.granted_to_peer.get_or_insert_default().add(grant);
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn finish(self, totals: &mut Counts, metadata: bool) -> (Vec<Stream>, bool) {
        let interleaved = self.client.interleaved || self.server.interleaved;
        totals.interleaved_data_connections += usize::from(interleaved);
        totals.multi_stream_connections += usize::from(self.streams.len() > 1);
        totals.streams += self.streams.len();
        totals.observed_connections += usize::from(
            metadata
                || [&self.client, &self.server].iter().any(|lane| {
                    let a = &lane.activity;
                    a.events != 0
                        || a.data.frames != 0
                        || a.stream_grants.frames != 0
                        || a.connection_grants.frames != 0
                }),
        );
        totals.client.add(&self.client.activity);
        totals.server.add(&self.server.activity);
        (self.streams.into_values().collect(), interleaved)
    }
}
