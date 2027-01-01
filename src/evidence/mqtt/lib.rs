//! A broker-only capture is not a bidirectional transcript. Never derive
//! client actions, session keys or inter-socket order from the capture.
mod exchange;
mod frame;
mod policy;

pub use exchange::{Position, Transaction};
pub use frame::{Frame, Side};
use gewyvern_evidence::framed::{self, Connection, Layout, Source};
pub use gewyvern_evidence::framed::{InputError, MAX_REPORT_BYTES};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
use policy::Policy;
pub use policy::{Counts, ExchangeSummary, Relation, State};
use serde::Serialize;

const KIND: &str = "mqtt_evidence";
const BACKEND: &str = "mqtt311_broker_frames";
const EXCHANGE: &str = "mqtt311_exchange_trace";

pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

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
        totals: &mut Counts,
        policy: &Policy,
    ) -> Result<Self, InputError> {
        let len = frames.len();
        if clean_session.is_some() && len == 0 {
            return Err(InputError::InvalidConnection(i));
        }
        let events = framed::map_events(i, frames, |j, (from, frame)| {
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
            ordered.then_some(())?;
            frame.record(from, totals, policy)?;
            Some(Event {
                event_index: j,
                from,
                frame,
                transaction_index: None,
                relation: None,
            })
        })?;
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

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    diagnose_with(text, policy::compiled())
}

/// Compare both publishing directions after all resumed sessions have
/// settled. A retransmitted frame is not another QoS handshake.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    diagnose(text)?.compare_ordered(client_completed, |s, _| s.completed_qos1 + s.completed_qos2)
}

fn diagnose_with(text: &str, policy: &Policy) -> Result<Report, InputError> {
    match Source::<Frame, exchange::Trace>::decode(text, BACKEND, EXCHANGE, Layout::Greeting)? {
        Source::Backend(capture, rows) => Report::captured(
            KIND,
            capture,
            rows,
            |i, row, totals| {
                Observation::read(
                    i,
                    row.outcome,
                    Some(row.server_payload_segments),
                    None,
                    row.events.into_iter().map(|frame| (Side::Broker, frame)),
                    totals,
                    policy,
                )
            },
            |t, _| t.frames,
        ),
        Source::Trace(rows) => Report::correlated(
            KIND,
            EXCHANGE,
            |totals| exchange::scan(rows, totals, policy),
            |t, _| t.frames,
        ),
    }
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
