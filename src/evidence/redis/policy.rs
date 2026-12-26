use super::super::machine;
use super::{Connection, Observed, Reply};

type ArrayErrorFrames = Option<usize>;

#[cfg(test)]
mod tests;

machine::policy!(serial, "redis_serial", ());

impl Policy {
    pub(super) fn accepts(&self, command: &str, (mut state, reply): Observed) -> bool {
        let Ok(stage) = machine::name::<Stage>(command) else {
            return false;
        };
        let (size, errors) = match reply {
            Reply::Array {
                elements,
                error_frames,
            } => (Some(elements.into()), error_frames),
            _ => (None, None),
        };
        self.select(stage, size, Some(state), |Fact::Clean| errors == Some(0))
            .project(&mut state);
        state == State::Paired
    }

    pub(super) fn timing(&self, event: &str, row: &Connection, loss: bool) -> Option<State> {
        let stage = machine::name(event).ok()?;
        let state = match (loss, row.outcome.as_str()) {
            (true, "missing_server_anchor") => State::ClientOnlyLoss,
            (true, _) => State::Loss,
            (_, "missing_server_anchor") => State::NoServer,
            (_, "framed") => State::Framed,
            _ => State::Withheld,
        };
        self.select(stage, Some(row.replies.len() as u64), Some(state), |_| {
            false
        })
        .next
    }
}
