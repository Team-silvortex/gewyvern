use super::super::machine;
use super::Operation;
use std::collections::BTreeMap;

type ByOperation = BTreeMap<Operation, usize>;
type ErrorsByStatus = BTreeMap<u16, usize>;
type PipelinedConnectionIndexes = Vec<usize>;

#[cfg(test)]
mod tests;

machine::policy!(binary, "memcached_binary", ());

impl Policy {
    #[inline]
    pub(super) fn step(
        &self,
        stage: Stage,
        state: Option<State>,
        op: Operation,
        reply: Option<super::Reply>,
    ) -> Decision {
        self.select(
            stage,
            reply.map(|r| r.status.into()),
            state,
            |fact| match fact {
                Fact::Quiet => op.quiet(),
                Fact::Read => op.read(),
                Fact::Empty => reply.is_some_and(|r| r.value_bytes == Some(0)),
                Fact::Operation(expected) => op == expected,
            },
        )
    }
}
