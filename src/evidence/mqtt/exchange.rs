//! A trace supplies serial connection order for each sanitized session tag.
//! Packet identifiers are allocated independently by the two publishers.
use super::policy::{Binding, BoundIndexes, Decision, Flow, Policy};
use super::{Counts, Event, ExchangeSummary, Frame, InputError, Observation, Side, State};
use gewyvern_evidence::framed::MAX_EVENTS;
use gewyvern_evidence::machine::settle;
use gewyvern_evidence::observations::bounded;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    pub(super) retain: bool,
    #[serde(skip)]
    pub(super) payload_bytes: u32,
}

#[derive(Default)]
struct Session {
    previous: Option<usize>,
    indexes: BoundIndexes,
}

impl Decision {
    fn record(self, event: &mut Event, summary: &mut ExchangeSummary) -> bool {
        event.relation = self.relation;
        summary.apply(self).gap.is_some()
    }
}

impl Session {
    fn observe(
        &mut self,
        event: &mut Event,
        at: Position,
        summary: &mut ExchangeSummary,
        policy: &Policy,
    ) -> Result<bool, InputError> {
        let (packet_id, publish) = match event.frame {
            Frame::Publish {
                packet_id,
                qos,
                dup,
                retain,
                payload_bytes,
            } => {
                // Validated QoS 0 has no ID. Classify it without entering the session index.
                let Some(id) = packet_id else {
                    return Ok(policy
                        .publish(None, qos, dup, retain, payload_bytes)
                        .record(event, summary));
                };
                (id, Some((qos, dup, retain, payload_bytes)))
            }
            Frame::Puback { packet_id }
            | Frame::Pubrec { packet_id }
            | Frame::Pubrel { packet_id }
            | Frame::Pubcomp { packet_id } => (packet_id, None),
            _ => return Ok(false),
        };
        let stage = event.frame.stage();
        let scope = policy
            .command(stage)
            .scope
            .ok_or(InputError::InvalidReport)?;
        let slot = self
            .indexes
            .slot_pending(scope, event.from, event.from.peer(), packet_id);
        let active = slot.index();
        let prior = active.map(|i| &summary.transactions[i]);
        let action = match publish {
            Some((qos, dup, retain, bytes)) => policy.publish(prior, qos, dup, retain, bytes),
            None => policy.control(stage, prior.map(|tx| tx.state)),
        };
        let gap = action.record(event, summary);
        if let Some(index) = active {
            if !slot.resolve(index, action) {
                return Err(InputError::InvalidReport);
            }
            let tx = &mut summary.transactions[index];
            action.project(&mut tx.state);
            match action.flow {
                Flow::Retry => tx.publish_retries += 1,
                Flow::RecordPubrec => tx.pubrec = Some(at),
                Flow::RecordPubrel => tx.pubrel = Some(at),
                Flow::Complete => tx.completed_at = Some(at),
                Flow::Link => {}
                _ => return Ok(gap),
            }
            event.transaction_index = Some(index);
        } else if let (Flow::Begin, Some(state), Some((qos, _, retain, payload_bytes))) =
            (action.flow, action.next, publish)
        {
            event.transaction_index =
                slot.begin(action, &mut summary.transactions, || Transaction {
                    publish: at,
                    publisher: event.from,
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
            if event.transaction_index.is_none() {
                return Err(InputError::InvalidReport);
            }
        }
        Ok(gap)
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
            let action = policy.session(session_present, session.previous);
            row.gap |= action.record(&mut row.events[0], &mut summary);
            if action.flow == Flow::Reset {
                for index in session.indexes.drain_pending() {
                    let tx = &mut summary.transactions[index];
                    let end = policy.finish(tx.state);
                    if end.project(&mut tx.state) {
                        tx.reset_at_connection_index = Some(i);
                    }
                }
            } else if action.flow == Flow::Link && session_present && session.previous.is_some() {
                row.resumed_from_connection_index = session.previous;
            } else {
                // An incomplete policy must not silently join two sessions.
                return Err(InputError::InvalidReport);
            }
            session.previous = (!trace.clean_session && action.bind == Binding::Keep).then_some(i);

            for event in row.events.iter_mut().skip(1) {
                let at = Position {
                    connection_index: i,
                    event_index: event.event_index,
                };
                row.gap |= session.observe(event, at, &mut summary, policy)?;
            }
        }
        rows.push(row);
    }
    // A later connection may have completed an earlier publish.
    settle!(policy, summary, summary.transactions[0..], |i, tx| (tx.state, Some(tx.qos.into())) => action {
        let origin = tx.publish.connection_index;
        rows[origin].gap |= action.gap.is_some();
        summary.completed_across_connections += usize::from(
            tx.completed_at.is_some_and(|at| at.connection_index != origin),
        );
    });
    Ok((rows, summary))
}
