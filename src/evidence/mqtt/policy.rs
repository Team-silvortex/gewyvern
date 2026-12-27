use super::{Side, Transaction};
use gewyvern_evidence::machine;

type RefusalsByCode = std::collections::BTreeMap<u8, usize>;
type PublishesByQos = [usize; 3];
type Transactions = Vec<Transaction>;

#[cfg(test)]
mod tests;

machine::policy! {
    wire;

    fn session(&self, present: bool, previous: Option<usize>)
        => (Stage::Session, Some(present.into()), None) {
        Fact::Previous => previous.is_some(),
        Fact::Duplicate | Fact::Same => false,
    }

    fn publish(&self, prior: Option<&Transaction>, qos: u8, dup: bool, retain: bool, bytes: u32)
        => (Stage::Publish, Some(qos.into()), prior.map(|tx| tx.state)) {
        Fact::Duplicate => dup,
        Fact::Same => prior.is_some_and(|tx| {
            (tx.qos, tx.retain, tx.payload_bytes) == (qos, retain, bytes)
        }),
        Fact::Previous => false,
    }

    fn control(&self, stage: Stage, state: Option<State>)
        => (stage, None, state) or Control { _ => false }

    fn finish(&self, state: State) => (Stage::Finish, None, Some(state)) { _ => false }
}
