//! A trace supplies serial connection order for each sanitized session tag.
//! Packet identifiers are allocated independently by the two publishers.
use super::{Event, Frame, InputError, Observation, Side};
use crate::export::observations::{bounded, object};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    session_tag: u32,
    clean_session: bool,
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    events: Vec<TraceEvent>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TraceEvent {
    from: Side,
    #[serde(deserialize_with = "object")]
    frame: Frame,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Position {
    pub connection_index: usize,
    pub event_index: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    AwaitPuback,
    AwaitPubrec,
    AwaitPubrel,
    AwaitPubcomp,
    Complete,
    SessionReset,
    Ambiguous,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Resumed,
    UnlinkedResume,
    NoAckRequired,
    Started,
    FirstSeenDup,
    PublishRetry,
    Progress,
    RepeatedPubrec,
    RepeatedPubrel,
    Completed,
    Unmatched,
    WrongStage,
    Ambiguous,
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

#[derive(Debug, Default, Serialize)]
pub struct ExchangeSummary {
    pub linked_resumptions: usize,
    pub unlinked_resumptions: usize,
    pub first_seen_dup: usize,
    pub publish_retries: usize,
    pub repeated_pubrec: usize,
    pub repeated_pubrel: usize,
    pub unmatched_controls: usize,
    pub wrong_stage_controls: usize,
    pub ambiguous_events: usize,
    pub completed_qos1: usize,
    pub completed_qos2: usize,
    pub completed_across_connections: usize,
    pub pending: usize,
    pub reset: usize,
    pub ambiguous: usize,
    pub transactions: Vec<Transaction>,
}

#[derive(Default)]
struct Session {
    previous: Option<usize>,
    pending: BTreeMap<(Side, u16), usize>,
}

impl Session {
    fn connect(&mut self, row: &mut Observation, i: usize, summary: &mut ExchangeSummary) {
        let first = &mut row.events[0];
        let Frame::Connack {
            session_present, ..
        } = first.frame
        else {
            return;
        };
        if session_present && self.previous.is_some() {
            summary.linked_resumptions += 1;
            row.resumed_from_connection_index = self.previous;
            first.relation = Some(Relation::Resumed);
        } else {
            if session_present {
                row.gap = true;
                summary.unlinked_resumptions += 1;
                first.relation = Some(Relation::UnlinkedResume);
            }
            for index in std::mem::take(&mut self.pending).into_values() {
                let tx = &mut summary.transactions[index];
                if tx.state != State::Ambiguous {
                    tx.state = State::SessionReset;
                    tx.reset_at_connection_index = Some(i);
                }
            }
        }
        self.previous = (row.clean_session == Some(false)).then_some(i);
    }

    fn observe(
        &mut self,
        event: &Event,
        at: Position,
        txs: &mut Vec<Transaction>,
    ) -> Option<(Relation, Option<usize>)> {
        use Relation::*;
        use State::*;
        let from = event.from;
        let key = match event.frame {
            Frame::Publish {
                packet_id: None, ..
            } => return Some((NoAckRequired, None)),
            Frame::Publish {
                packet_id: Some(id),
                qos,
                dup,
                retain,
                payload_bytes,
            } => {
                let key = (from, id);
                if let Some(&index) = self.pending.get(&key) {
                    let tx = &mut txs[index];
                    if dup
                        && matches!(tx.state, AwaitPuback | AwaitPubrec | AwaitPubrel)
                        && tx.qos == qos
                        && tx.retain == retain
                        && tx.payload_bytes == payload_bytes
                    {
                        tx.publish_retries += 1;
                        return Some((PublishRetry, Some(index)));
                    }
                    // Overlap or conflicting metadata: do not guess which
                    // publication the next acknowledgement belongs to.
                    tx.state = State::Ambiguous;
                    return Some((Relation::Ambiguous, None));
                }
                let index = txs.len();
                self.pending.insert(key, index);
                txs.push(Transaction {
                    publish: at,
                    publisher: from,
                    packet_id: id,
                    qos,
                    state: if qos == 1 { AwaitPuback } else { AwaitPubrec },
                    publish_retries: 0,
                    pubrec: None,
                    pubrel: None,
                    completed_at: None,
                    reset_at_connection_index: None,
                    retain,
                    payload_bytes,
                });
                return Some((if dup { FirstSeenDup } else { Started }, Some(index)));
            }
            // PUBREL travels in the original publication direction.
            Frame::Pubrel { packet_id } => (from, packet_id),
            Frame::Puback { packet_id }
            | Frame::Pubrec { packet_id }
            | Frame::Pubcomp { packet_id } => (from.peer(), packet_id),
            _ => return None,
        };
        let Some(&index) = self.pending.get(&key) else {
            return Some((Unmatched, None));
        };
        let tx = &mut txs[index];
        let relation = match (tx.state, &event.frame) {
            (State::Ambiguous, _) => return Some((Relation::Ambiguous, None)),
            (AwaitPuback, Frame::Puback { .. }) | (AwaitPubcomp, Frame::Pubcomp { .. }) => {
                self.pending.remove(&key);
                tx.completed_at = Some(at);
                tx.state = Complete;
                Completed
            }
            (AwaitPubrec, Frame::Pubrec { .. }) => {
                tx.pubrec = Some(at);
                tx.state = AwaitPubrel;
                Progress
            }
            (AwaitPubrel, Frame::Pubrel { .. }) => {
                tx.pubrel = Some(at);
                tx.state = AwaitPubcomp;
                Progress
            }
            (AwaitPubrel | AwaitPubcomp, Frame::Pubrec { .. }) => RepeatedPubrec,
            (AwaitPubcomp, Frame::Pubrel { .. }) => RepeatedPubrel,
            _ => return Some((WrongStage, None)),
        };
        Some((relation, Some(index)))
    }
}

impl ExchangeSummary {
    fn record(&mut self, relation: Relation) -> bool {
        use Relation::*;
        match relation {
            PublishRetry => self.publish_retries += 1,
            RepeatedPubrec => self.repeated_pubrec += 1,
            RepeatedPubrel => self.repeated_pubrel += 1,
            FirstSeenDup => self.first_seen_dup += 1,
            Ambiguous => self.ambiguous_events += 1,
            WrongStage => self.wrong_stage_controls += 1,
            Unmatched => self.unmatched_controls += 1,
            _ => {}
        }
        matches!(relation, FirstSeenDup | Ambiguous | WrongStage | Unmatched)
    }

    // A later resumption can finish an earlier transaction. Mark remaining
    // gaps on the original row only after visiting every connection.
    fn finish(&mut self, rows: &mut [Observation]) {
        for tx in &self.transactions {
            if let Some(at) = tx.completed_at {
                self.completed_qos1 += usize::from(tx.qos == 1);
                self.completed_qos2 += usize::from(tx.qos == 2);
                self.completed_across_connections +=
                    usize::from(at.connection_index != tx.publish.connection_index);
                continue;
            }
            rows[tx.publish.connection_index].gap = true;
            match tx.state {
                State::SessionReset => self.reset += 1,
                State::Ambiguous => self.ambiguous += 1,
                _ => self.pending += 1,
            }
        }
    }
}

pub(super) fn scan(traces: Vec<Trace>) -> Result<(Vec<Observation>, ExchangeSummary), InputError> {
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
        )?;
        // A rejected connection neither establishes nor clears a prior session.
        if matches!(row.events[0].frame, Frame::Connack { return_code: 0, .. }) {
            let session = sessions.entry(trace.session_tag).or_default();
            session.connect(&mut row, i, &mut summary);
            for event in row.events.iter_mut().skip(1) {
                let at = Position {
                    connection_index: i,
                    event_index: event.event_index,
                };
                if let Some((relation, index)) =
                    session.observe(event, at, &mut summary.transactions)
                {
                    event.relation = Some(relation);
                    event.transaction_index = index;
                    row.gap |= summary.record(relation);
                }
            }
        }
        rows.push(row);
    }
    summary.finish(&mut rows);
    Ok((rows, summary))
}
