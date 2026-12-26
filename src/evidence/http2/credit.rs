//! An accounting model for *ordered* traces starting at connection setup.
//! An advertisement is applied at its supplied index. This is not a sender
//! measurement and cannot be applied to the two independent capture lanes.
use super::frame::{DEFAULT_WINDOW, MAX_ID};
use super::{Frame, Side};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct Credit {
    pub sender: Side,
    pub connection_octets: i64,
    pub initial_window_octets: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_octets: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjusted_streams: Option<Box<AdjustedStreams>>,
    pub conflict: bool,
}

/// One bounded summary per SETTINGS change, not a copy of every stream.
#[derive(Debug, Serialize)]
pub struct AdjustedStreams {
    pub open: usize,
    pub negative: usize,
    pub zero: usize,
    pub lowest_stream_id: u32,
    pub lowest_octets: i64,
    pub highest_stream_id: u32,
    pub highest_octets: i64,
}

struct Budget {
    connection: i64,
    initial: u32,
    // A change to INITIAL_WINDOW_SIZE applies to every active stream.
    // Track only the per-stream difference from that shared baseline.
    offsets: BTreeMap<u32, i64>,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            connection: DEFAULT_WINDOW.into(),
            initial: DEFAULT_WINDOW,
            offsets: BTreeMap::new(),
        }
    }
}

impl Budget {
    fn change(&mut self, id: u32, delta: i64) -> Option<i64> {
        let offset = self.offsets.get_mut(&id)?;
        *offset += delta;
        Some(*offset + i64::from(self.initial))
    }

    fn resize(&mut self, initial: u32) -> Option<Box<AdjustedStreams>> {
        self.initial = initial;
        let (&id, &offset) = self.offsets.first_key_value()?;
        let first = offset + i64::from(initial);
        let mut result = AdjustedStreams {
            open: self.offsets.len(),
            negative: 0,
            zero: 0,
            lowest_stream_id: id,
            lowest_octets: first,
            highest_stream_id: id,
            highest_octets: first,
        };
        // The map's ID order makes the lowest ID the tie-breaker at both ends.
        for (&id, &offset) in &self.offsets {
            let available = offset + i64::from(initial);
            result.negative += usize::from(available < 0);
            result.zero += usize::from(available == 0);
            if available < result.lowest_octets {
                result.lowest_stream_id = id;
                result.lowest_octets = available;
            }
            if available > result.highest_octets {
                result.highest_stream_id = id;
                result.highest_octets = available;
            }
        }
        Some(Box::new(result))
    }
}

#[derive(Default)]
pub(super) struct Ledger {
    client: Budget,
    server: Budget,
}

impl Ledger {
    fn budget(&mut self, sender: Side) -> &mut Budget {
        match sender {
            Side::Client => &mut self.client,
            Side::Server => &mut self.server,
        }
    }

    pub fn apply(&mut self, from: Side, frame: &Frame, linked: bool) -> Option<Credit> {
        match *frame {
            Frame::RequestHeaders {
                stream_id,
                end_stream,
            } if linked => {
                self.server.offsets.insert(stream_id, 0);
                if !end_stream {
                    self.client.offsets.insert(stream_id, 0);
                }
            }
            Frame::RstStream { stream_id, .. } | Frame::RequestHeaders { stream_id, .. } => {
                // A reset or an ambiguous second start retires both budgets.
                self.client.offsets.remove(&stream_id);
                self.server.offsets.remove(&stream_id);
            }
            _ => {}
        }
        let credit = self.account(from, frame);
        if linked
            && frame.ends()
            && let Some(id) = frame.stream_id()
        {
            self.budget(from).offsets.remove(&id);
        }
        credit
    }

    fn account(&mut self, from: Side, frame: &Frame) -> Option<Credit> {
        let sender = match frame {
            Frame::Data { .. } => from,
            Frame::WindowUpdate { .. } | Frame::SettingsInitialWindowSize { .. } => from.peer(),
            _ => return None,
        };
        let budget = self.budget(sender);
        let limit = i64::from(MAX_ID);
        let mut stream_octets = None;
        let mut adjusted_streams = None;
        let conflict = match *frame {
            Frame::SettingsInitialWindowSize {
                initial_window_octets,
                ..
            } => {
                adjusted_streams = budget.resize(initial_window_octets);
                adjusted_streams
                    .as_ref()
                    .is_some_and(|s| s.highest_octets > limit)
            }
            Frame::WindowUpdate {
                stream_id: 0,
                increment_octets,
            } => {
                budget.connection += i64::from(increment_octets);
                budget.connection > limit
            }
            Frame::WindowUpdate {
                stream_id,
                increment_octets,
            } => {
                stream_octets = budget.change(stream_id, i64::from(increment_octets));
                stream_octets.is_some_and(|balance| balance > limit)
            }
            Frame::Data {
                stream_id,
                flow_controlled_octets,
                ..
            } => {
                let cost = i64::from(flow_controlled_octets);
                budget.connection -= cost;
                // Even unassociated DATA uses connection credit. Never create
                // stream credit for a missing request or a retired half.
                stream_octets = budget.change(stream_id, -cost);
                cost != 0
                    && (budget.connection < 0 || stream_octets.is_some_and(|balance| balance < 0))
            }
            _ => return None,
        };
        Some(Credit {
            sender,
            connection_octets: budget.connection,
            initial_window_octets: budget.initial,
            stream_octets,
            adjusted_streams,
            conflict,
        })
    }
}
