use crate::reply::Code as Operation;
use gewyvern_evidence::machine;
use std::collections::BTreeMap;

type ByOperation = BTreeMap<super::Operation, usize>;
type ErrorsByStatus = BTreeMap<u16, usize>;
type PipelinedConnectionIndexes = Vec<usize>;

#[cfg(test)]
mod tests;

machine::policy! {
    fn identity(&self) => (Stage::Identity, None, None) { _ => false }

    fn step(&self, stage: Stage, state: Option<State>, op: super::Operation, reply: Option<super::Reply>)
        => (stage, reply.map(|r| r.status.into()), state) {
        Fact::Quiet => op.quiet(),
        Fact::Read => op.read(),
        Fact::Empty => reply.is_some_and(|r| r.value_bytes == Some(0)),
        Fact::Operation(expected) => op.code() == expected,
    }
}
