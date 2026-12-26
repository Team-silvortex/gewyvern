//! A trace supplies serial connection order for each sanitized session tag.
//! Packet identifiers are allocated independently by the two publishers.
use super::super::framed::MAX_EVENTS;
use super::policy::{Decision, Fact, Flow, Policy, Stage};
use super::{Counts, Event, Frame, InputError, Observation, Side};
use super::{ExchangeSummary, State};
use crate::export::observations::bounded;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, btree_map::Entry};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    session_tag: u32,
    clean_session: bool,
    #[serde(deserialize_with = "bounded::<_, _, MAX_EVENTS>")]
    events: Vec<TraceEvent>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TraceEvent {
    from: Side,
    frame: Frame,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Position {
    pub connection_index: usize,
    pub event_index: usize,
}

#[derive(Debug, Serialize)]
pub struct Transaction {
    pub publish: Position,
    pub publisher: Side,
    pub packet_id: u16,
    pub qos: u8,
    pub state: State,
    pub publish_retries: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pubrec: Option<Position>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pubrel: Option<Position>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<Position>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_at_connection_index: Option<usize>,
    #[serde(skip)]
    retain: bool,
    #[serde(skip)]
    payload_bytes: u32,
}

#[derive(Default)]
struct Session {
    previous: Option<usize>,
    pending: [BTreeMap<u16, usize>; 2],
}

impl Decision {
    fn record(self, event: &mut Event, summary: &mut ExchangeSummary) -> bool {
        event.relation = self.relation;
        self.tally.increment(summary);
        self.gap.is_some()
    }
}

impl Session {
    fn observe(
        &mut self,
        event: &mut Event,
        at: Position,
        summary: &mut ExchangeSummary,
        policy: &Policy,
    ) -> bool {
        // The ID namespace is independent in each direction. PUBREL travels
        // from the publisher, not from the peer sending the other controls.
        let from = event.from;
        let (publisher, packet_id, publish) = match event.frame {
            Frame::Publish {
                packet_id,
                qos,
                dup,
                retain,
                payload_bytes,
            } => (from, packet_id, Some((qos, dup, retain, payload_bytes))),
            Frame::Pubrel { packet_id } => (from, Some(packet_id), None),
            Frame::Puback { packet_id }
            | Frame::Pubrec { packet_id }
            | Frame::Pubcomp { packet_id } => (from.peer(), Some(packet_id), None),
            _ => return false,
        };
        let slot = packet_id.map(|id| self.pending[publisher as usize].entry(id));
        let prior = match &slot {
            Some(Entry::Occupied(slot)) => Some(&summary.transactions[*slot.get()]),
            _ => None,
        };
        let state = prior.map(|tx| tx.state);
        let stage = event.frame.stage();
        let action = match publish {
            Some((qos, dup, retain, payload_bytes)) => {
                policy.step(stage, Some(qos), state, |fact| match fact {
                    Fact::Duplicate => dup,
                    Fact::Same => prior.is_some_and(|tx| {
                        (tx.qos, tx.retain, tx.payload_bytes) == (qos, retain, payload_bytes)
                    }),
                    Fact::Previous => false,
                })
            }
            None => policy.control(stage, state),
        };
        let gap = action.record(event, summary);
        let Some(slot) = slot else { return gap };
        match slot {
            Entry::Occupied(slot) => {
                let index = *slot.get();
                let tx = &mut summary.transactions[index];
                action.project(&mut tx.state);
                match action.flow {
                    Flow::Retry => tx.publish_retries += 1,
                    Flow::RecordPubrec => tx.pubrec = Some(at),
                    Flow::RecordPubrel => tx.pubrel = Some(at),
                    Flow::Complete => {
                        slot.remove();
                        tx.completed_at = Some(at);
                    }
                    Flow::Link => {}
                    _ => return gap,
                }
                event.transaction_index = Some(index);
            }
            Entry::Vacant(slot) => {
                let (Flow::Begin, Some(state), Some((qos, _, retain, payload_bytes))) =
                    (action.flow, action.next, publish)
                else {
                    return gap;
                };
                let index = summary.transactions.len();
                let packet_id = *slot.key();
                slot.insert(index);
                event.transaction_index = Some(index);
                summary.transactions.push(Transaction {
                    publish: at,
                    publisher,
                    packet_id,
                    qos,
                    state,
                    publish_retries: 0,
                    pubrec: None,
                    pubrel: None,
                    completed_at: None,
                    reset_at_connection_index: None,
                    retain,
                    payload_bytes,
                });
            }
        }
        gap
    }
}

impl ExchangeSummary {
    // Only the final state, after all resumptions, can mark the original row.
    fn finish(&mut self, rows: &mut [Observation], policy: &Policy) {
        for index in 0..self.transactions.len() {
            let tx = &self.transactions[index];
            let action = policy.summary(tx.state, Some(tx.qos.into()));
            let origin = tx.publish.connection_index;
            rows[origin].gap |= action.gap.is_some();
            self.completed_across_connections += usize::from(
                tx.completed_at
                    .is_some_and(|at| at.connection_index != origin),
            );
            action.tally.increment(self);
        }
    }
}

pub(super) fn scan(
    traces: Vec<Trace>,
    totals: &mut Counts,
    policy: &Policy,
) -> Result<(Vec<Observation>, ExchangeSummary), InputError> {
    let mut summary = ExchangeSummary::default();
    let mut sessions = BTreeMap::<u32, Session>::new();
    let mut rows = Vec::with_capacity(traces.len());
    for (i, trace) in traces.into_iter().enumerate() {
        if trace.session_tag == 0 {
            return Err(InputError::InvalidConnection(i));
        }
        let mut row = Observation::read(
            i,
            "trace".into(),
            None,
            Some(trace.clean_session),
            trace.events.into_iter().map(|e| (e.from, e.frame)),
            totals,
            policy,
        )?;
        // A rejected connection neither establishes nor clears a prior session.
        if let Frame::Connack {
            return_code: 0,
            session_present,
        } = row.events[0].frame
        {
            let session = sessions.entry(trace.session_tag).or_default();
            let action = policy.step(Stage::Session, Some(session_present.into()), None, |fact| {
                fact == Fact::Previous && session.previous.is_some()
            });
            row.gap |= action.record(&mut row.events[0], &mut summary);
            if action.flow == Flow::Reset {
                for index in std::mem::take(&mut session.pending)
                    .into_iter()
                    .flat_map(BTreeMap::into_values)
                {
                    let tx = &mut summary.transactions[index];
                    let end = policy.step(Stage::Finish, None, Some(tx.state), |_| false);
                    if let Some(next) = end.next {
                        tx.state = next;
                        tx.reset_at_connection_index = Some(i);
                    }
                }
            } else if action.flow == Flow::Link && session.previous.is_some() {
                row.resumed_from_connection_index = session.previous;
            } else {
                // An incomplete policy must not silently join two sessions.
                return Err(InputError::InvalidReport);
            }
            session.previous = (row.clean_session == Some(false)).then_some(i);

            for event in row.events.iter_mut().skip(1) {
                let at = Position {
                    connection_index: i,
                    event_index: event.event_index,
                };
                row.gap |= session.observe(event, at, &mut summary, policy);
            }
        }
        rows.push(row);
    }
    summary.finish(&mut rows, policy);
    Ok((rows, summary))
}
