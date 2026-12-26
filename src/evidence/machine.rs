//! Bind the offline host's names once. The portable IR owns all dispatch.
mod bindings;
#[cfg(test)]
pub(super) mod tests;
pub(super) use bindings::{events, policy};

use gewylang_ir::{TransitionGuard as Guard, TransitionTable};
use serde::de::{
    DeserializeOwned,
    value::{Error, StrDeserializer},
};
use std::ops::RangeInclusive;

type Machine<S, C, F, A> = TransitionTable<Guard<S, C, F>, A>;

type Row<'a, E, A> = (E, Option<RangeInclusive<u64>>, &'a [&'a str], A);

/// Shared selectors for typed policies. Keep the summary event beside its
/// compiled table so a host cannot accidentally select a mutating row.
pub(super) struct Policy<E, S, C, F, A>(pub Machine<S, C, F, A>, E);

pub(super) fn name<T: DeserializeOwned>(atom: &str) -> Result<T, &'static str> {
    T::deserialize(StrDeserializer::<Error>::new(atom)).map_err(|_| "unknown transition symbol")
}

impl<E, S, C, F, A> Policy<E, S, C, F, A>
where
    E: Copy + Into<u8>,
    S: DeserializeOwned + Copy + Eq,
    C: DeserializeOwned + Copy + Eq + Default,
    F: DeserializeOwned + Copy + Eq,
    A: Copy + Default,
{
    pub fn new(summary: E) -> Self {
        Self(Machine::default(), summary)
    }

    pub fn insert(
        &mut self,
        finish: E,
        (event, value, keys, action): Row<'_, E, A>,
        changes_state: impl FnOnce(A) -> bool,
    ) -> Result<(), &'static str> {
        let event = event.into();
        if event == self.1.into()
            && (keys.len() > 1
                || keys.iter().any(|key| !key.starts_with("state."))
                || changes_state(action))
        {
            return Err("a summary only reads state and an optional number");
        }
        if keys == ["command"] && value.is_none() {
            return self.0.insert_command(event, action);
        }
        if value
            .as_ref()
            .is_some_and(|r| *r.end() > u64::from(u16::MAX))
        {
            return Err("numeric selector out of range");
        }
        let mut guards = Vec::with_capacity(keys.len());
        for &key in keys {
            guards.push(match key {
                "command" => return Err("command boundaries cannot be conditional"),
                "orphan" => Guard::Orphan,
                "missing" if value.is_none() => Guard::Missing,
                "missing" => return Err("missing value cannot match a numeric selector"),
                "gap" => Guard::Gap,
                _ => match key.split_once('.') {
                    Some(("state", s)) => Guard::State(name(s)?),
                    Some(("unless", s)) => Guard::Unless(name(s)?),
                    Some(("cause", c)) if event == finish.into() => Guard::Cause(name(c)?),
                    Some(("cause", _)) => return Err("a cause requires the finish event"),
                    Some(_) => return Err("unknown transition guard qualifier"),
                    None => Guard::Fact(name(key)?),
                },
            });
        }
        self.0.insert(event, value, guards, action)
    }

    #[inline]
    pub fn select(
        &self,
        event: E,
        number: Option<u64>,
        state: Option<S>,
        fact: impl FnMut(F) -> bool,
    ) -> A {
        self.0
            .step(event.into(), number, state, C::default(), false, fact)
            .unwrap_or_default()
    }

    pub fn summary(&self, state: S, value: Option<u64>) -> A {
        self.select(self.1, value, Some(state), |_| false)
    }

    pub fn raw(&self, stage: E, code: Option<u16>) -> A {
        code.and_then(|c| self.0.raw(stage.into(), c.into()))
            .unwrap_or_default()
    }

    #[inline]
    pub fn command(&self, stage: E) -> A {
        self.0.command(stage.into()).unwrap_or_default()
    }
}
