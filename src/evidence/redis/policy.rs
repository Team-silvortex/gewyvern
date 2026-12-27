use super::{Connection, Observed, Reply};
use gewyvern_evidence::machine;

type ArrayErrorFrames = Option<usize>;

#[cfg(test)]
mod tests;

machine::policy! {
    fn sample(&self, stage: Stage, state: State, reply: Reply)
        => (stage, match reply {
            Reply::Array { elements, .. } => Some(elements.into()),
            _ => None,
        }, Some(state)) {
        Fact::Clean => matches!(reply, Reply::Array { error_frames: Some(0), .. }),
    }

    fn coverage(&self, stage: Stage, state: State, replies: usize)
        => (stage, Some(replies as u64), Some(state)) { _ => false }
}

impl Policy {
    pub(super) fn accepts(&self, command: &str, (mut state, reply): Observed) -> bool {
        machine::name(command).is_ok_and(|stage| {
            self.sample(stage, state, reply).project(&mut state);
            state == State::Paired
        })
    }

    pub(super) fn timing(&self, event: &str, row: &Connection, loss: bool) -> Option<State> {
        let state = match (loss, row.outcome.as_str()) {
            (true, "missing_server_anchor") => State::ClientOnlyLoss,
            (true, _) => State::Loss,
            (_, "missing_server_anchor") => State::NoServer,
            (_, "framed") => State::Framed,
            _ => State::Withheld,
        };
        self.coverage(machine::name(event).ok()?, state, row.replies.len())
            .next
    }
}
