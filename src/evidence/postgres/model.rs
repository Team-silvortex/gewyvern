use crate::evidence::tcp::present;
use crate::live_capture::postgres::SQLSTATES;
use serde::{Deserialize, Deserializer, Serialize, de::value::StringDeserializer};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Ready,
    DataRow,
    ErrorResponse,
    NotificationResponse,
    NoticeResponse,
    ParameterStatus,
    Query,
    Parse,
    Bind,
    DescribeStatement,
    DescribePortal,
    Execute,
    Close,
    Flush,
    Sync,
    ParseComplete,
    BindComplete,
    ParameterDescription,
    RowDescription,
    NoData,
    CommandComplete,
    EmptyQueryResponse,
    PortalSuspended,
    CloseComplete,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    I,
    T,
    E,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    BeforeFirstReady,
    AfterFirstReady,
}

// Even unit enum variants must be JSON strings, not externally tagged maps.
fn literal<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    T::deserialize(StringDeserializer::new(String::deserialize(d)?))
}

fn optional<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    literal(d).map(Some)
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    #[serde(rename = "type", deserialize_with = "literal")]
    pub kind: Kind,
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    pub state: Option<State>,
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    pub phase: Option<Phase>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub sqlstate_bucket: Option<String>,
}

impl Event {
    pub(super) fn valid(&self, exchange: bool, anchored: bool) -> bool {
        use Kind::*;
        if !exchange
            && !matches!(
                self.kind,
                Ready | ErrorResponse | DataRow | NotificationResponse
            )
        {
            return false;
        }
        match (
            self.kind,
            self.state,
            self.phase,
            self.sqlstate_bucket.as_deref(),
        ) {
            (Ready, Some(_), None, None) => true,
            (ErrorResponse, None, phase, Some(code)) => {
                let expected = if anchored {
                    Phase::AfterFirstReady
                } else {
                    Phase::BeforeFirstReady
                };
                SQLSTATES.contains(&code)
                    && (phase == Some(expected) || (exchange && phase.is_none()))
            }
            (Ready | ErrorResponse, ..) => false,
            (_, None, None, None) => anchored,
            _ => false,
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub events: usize,
    pub data_rows: usize,
    pub notifications: usize,
    pub errors: usize,
    pub before_first_ready_errors: usize,
    pub errors_by_sqlstate: BTreeMap<String, usize>,
    pub ready_by_state: BTreeMap<State, usize>,
    pub transitions: BTreeMap<String, usize>,
    pub failed_intervals: usize,
    pub left_failed_state: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Ready {
    pub event_index: usize,
    pub state: State,
}

#[derive(Debug, Serialize)]
pub struct ErrorLink {
    pub event_index: usize,
    pub sqlstate_bucket: String,
    pub previous_ready: Option<Ready>,
    pub next_ready: Option<Ready>,
}

#[derive(Debug, Serialize)]
pub struct FailedInterval {
    pub first_failed_ready_index: usize,
    pub last_failed_ready_index: usize,
    pub left_at: Option<Ready>,
}

#[derive(Debug, Default, Serialize)]
pub struct StateLinks {
    pub errors: Vec<ErrorLink>,
    pub failed_intervals: Vec<FailedInterval>,
    pub last_ready: Option<Ready>,
}

impl StateLinks {
    pub(super) fn scan(
        events: &[Event],
        exchange: bool,
        totals: &mut Counts,
    ) -> Result<Self, usize> {
        let mut links = Self::default();
        let mut unlinked = 0;
        totals.events += events.len();
        for (i, event) in events.iter().enumerate() {
            if !event.valid(exchange, links.last_ready.is_some()) {
                return Err(i);
            }
            match event.kind {
                Kind::Ready => {
                    let state = event.state.ok_or(i)?;
                    let current = Ready {
                        event_index: i,
                        state,
                    };
                    *totals.ready_by_state.entry(state).or_default() += 1;
                    if let Some(prior) = links.last_ready {
                        let transition = format!("{:?}->{state:?}", prior.state);
                        *totals.transitions.entry(transition).or_default() += 1;
                        for error in &mut links.errors[unlinked..] {
                            error.next_ready = Some(current);
                        }
                    }
                    // A startup error is not a request with a recovery boundary.
                    unlinked = links.errors.len();
                    if let Some(span) = links
                        .failed_intervals
                        .last_mut()
                        .filter(|s| s.left_at.is_none())
                    {
                        if state == State::E {
                            span.last_failed_ready_index = i;
                        } else {
                            span.left_at = Some(current);
                            totals.left_failed_state += 1;
                        }
                    } else if state == State::E {
                        totals.failed_intervals += 1;
                        links.failed_intervals.push(FailedInterval {
                            first_failed_ready_index: i,
                            last_failed_ready_index: i,
                            left_at: None,
                        });
                    }
                    links.last_ready = Some(current);
                }
                Kind::DataRow => totals.data_rows += 1,
                Kind::NotificationResponse => totals.notifications += 1,
                Kind::ErrorResponse => {
                    totals.errors += 1;
                    totals.before_first_ready_errors += usize::from(links.last_ready.is_none());
                    let bucket = event.sqlstate_bucket.as_ref().ok_or(i)?;
                    *totals.errors_by_sqlstate.entry(bucket.clone()).or_default() += 1;
                    links.errors.push(ErrorLink {
                        event_index: i,
                        sqlstate_bucket: bucket.clone(),
                        previous_ready: links.last_ready,
                        next_ready: None,
                    });
                }
                _ => {}
            }
        }
        Ok(links)
    }
}
