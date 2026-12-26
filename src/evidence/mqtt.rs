//! A broker-only capture is not a bidirectional transcript. Never derive
//! client actions, session keys or inter-socket order from the capture.
mod exchange;
mod frame;

use super::framed::{self, Connection, Layout, Source};
pub use super::framed::{InputError, MAX_REPORT_BYTES};
pub use exchange::{ExchangeSummary, Position, Relation, State, Transaction};
pub use frame::{Frame, Side};
use serde::Serialize;
use std::collections::BTreeMap;

const KIND: &str = "mqtt_evidence";
const BACKEND: &str = "mqtt311_broker_frames";
const EXCHANGE: &str = "mqtt311_exchange_trace";

pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub frames: usize,
    pub accepted: usize,
    pub session_present: usize,
    pub refused: usize,
    pub refusals_by_code: BTreeMap<u8, usize>,
    pub publishes_by_qos: [usize; 3],
    pub dup_publishes: usize,
    pub retained_publishes: usize,
    pub publish_payload_bytes: u64,
    pub puback: usize,
    pub pubrec: usize,
    pub pubrel: usize,
    pub pubcomp: usize,
    pub suback: usize,
    pub refused_filters: usize,
    pub unsuback: usize,
    pub pingresp: usize,
}

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_payload_segments: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clean_session: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resumed_from_connection_index: Option<usize>,
    pub events: Vec<Event>,
    #[serde(skip)]
    gap: bool,
}

#[derive(Debug, Serialize)]
pub struct Event {
    pub event_index: usize,
    pub from: Side,
    #[serde(flatten)]
    pub frame: Frame,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relation: Option<Relation>,
}

impl Connection for Observation {
    fn outcome(&self) -> &str {
        &self.outcome
    }

    fn unresolved(&self) -> bool {
        self.gap
    }
}

impl Observation {
    fn read(
        i: usize,
        outcome: String,
        segments: Option<u32>,
        clean_session: Option<bool>,
        frames: impl ExactSizeIterator<Item = (Side, Frame)>,
    ) -> Result<Self, InputError> {
        let len = frames.len();
        if clean_session.is_some() && len == 0 {
            return Err(InputError::InvalidConnection(i));
        }
        let mut events = Vec::with_capacity(len);
        for (j, (from, frame)) in frames.enumerate() {
            let ordered = match &frame {
                Frame::Connack {
                    return_code,
                    session_present,
                } => {
                    j == 0
                        && (*return_code == 0 || len == 1)
                        && !(clean_session == Some(true) && *session_present)
                }
                _ => j != 0,
            };
            if !ordered || !frame.valid(from) {
                return Err(InputError::InvalidEvent(i, j));
            }
            events.push(Event {
                event_index: j,
                from,
                frame,
                transaction_index: None,
                relation: None,
            });
        }
        Ok(Self {
            outcome,
            server_payload_segments: segments,
            clean_session,
            resumed_from_connection_index: None,
            events,
            gap: false,
        })
    }
}

impl Counts {
    fn record(&mut self, frame: &Frame) {
        self.frames += 1;
        match frame {
            Frame::Connack {
                return_code: 0,
                session_present,
            } => {
                self.accepted += 1;
                self.session_present += usize::from(*session_present);
            }
            Frame::Connack { return_code, .. } => {
                self.refused += 1;
                *self.refusals_by_code.entry(*return_code).or_default() += 1;
            }
            Frame::Publish {
                qos,
                dup,
                retain,
                payload_bytes,
                ..
            } => {
                self.publishes_by_qos[*qos as usize] += 1;
                self.dup_publishes += usize::from(*dup);
                self.retained_publishes += usize::from(*retain);
                self.publish_payload_bytes += u64::from(*payload_bytes);
            }
            Frame::Puback { .. } => self.puback += 1,
            Frame::Pubrec { .. } => self.pubrec += 1,
            Frame::Pubrel { .. } => self.pubrel += 1,
            Frame::Pubcomp { .. } => self.pubcomp += 1,
            Frame::Suback { codes, .. } => {
                self.suback += 1;
                self.refused_filters += codes.iter().filter(|&&c| c == 128).count();
            }
            Frame::Unsuback { .. } => self.unsuback += 1,
            Frame::Pingresp {} => self.pingresp += 1,
        }
    }
}

impl Report {
    fn add(&mut self, row: Observation) {
        for event in &row.events {
            self.totals.record(&event.frame);
        }
        self.push(row);
    }
}

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let input =
        Source::<Frame, exchange::Trace>::decode(text, BACKEND, EXCHANGE, Layout::Greeting)?;
    let mut report = match input {
        Source::Backend(saved) => {
            let (mut report, rows) = Report::backend(KIND, BACKEND, saved)?;
            for (i, row) in rows.into_iter().enumerate() {
                report.add(Observation::read(
                    i,
                    row.outcome,
                    Some(row.server_payload_segments),
                    None,
                    row.events.into_iter().map(|frame| (Side::Broker, frame)),
                )?);
            }
            report
        }
        Source::Trace(rows) => {
            let mut report = Report::new(KIND, EXCHANGE, rows.len());
            let (observations, summary) = exchange::scan(rows)?;
            for observation in observations {
                report.add(observation);
            }
            report.exchange_summary = Some(summary);
            report
        }
    };
    report.finish(report.totals.frames);
    Ok(report)
}
