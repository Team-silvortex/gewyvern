//! Ordered, host-bound transitions over decoded events. No wire or product types.
use alloc::{boxed::Box, vec::Vec};
use core::ops::RangeInclusive;

/// A command boundary is distinct from a decoded event without a numeric value.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum TransitionInput {
    Command,
    Observation(Option<u64>),
}

/// Facts are host-defined. These selectors are shared across event hosts.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum TransitionGuard<S, C, F> {
    State(S),
    Unless(S),
    Cause(C),
    Fact(F),
    Orphan,
    Missing,
    Gap,
}

impl<S: Eq, C: Eq, F> TransitionGuard<S, C, F> {
    /// Dynamic tables and pre-bound selectors share the same absence semantics.
    #[inline]
    pub fn matches(
        self,
        value: Option<u64>,
        state: Option<S>,
        cause: C,
        gap: bool,
        fact: impl FnOnce(F) -> bool,
    ) -> bool {
        match self {
            Self::State(s) => state == Some(s),
            Self::Unless(s) => state.is_some_and(|current| current != s),
            Self::Cause(c) => cause == c,
            Self::Orphan => state.is_none(),
            Self::Missing => value.is_none(),
            Self::Gap => gap,
            Self::Fact(f) => fact(f),
        }
    }
}

struct Rule<G, A> {
    lo: u64,
    hi: u64,
    // An explicit 0..=u64::MAX still requires an observation.
    numbered: bool,
    guards: Box<[G]>,
    action: A,
}

struct Event<G, A> {
    command: Option<A>,
    raw: Vec<(u64, u64, A)>,
    rows: Vec<Rule<G, A>>,
}

/// The host interns event names into byte-sized indexes and binds facts and effects.
/// Matching borrows the action and performs no allocation.
pub struct TransitionTable<G, A> {
    events: Vec<Event<G, A>>,
    count: usize,
}

impl<G, A> Default for TransitionTable<G, A> {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            count: 0,
        }
    }
}

impl<G: Copy + Eq, A: Copy> TransitionTable<G, A> {
    fn event(&mut self, id: u8) -> Result<&mut Event<G, A>, &'static str> {
        if self.count >= 128 {
            return Err("transition budget exceeded");
        }
        let index = usize::from(id);
        if self.events.len() <= index {
            self.events.resize_with(index + 1, || Event {
                command: None,
                raw: Vec::new(),
                rows: Vec::new(),
            });
        }
        Ok(&mut self.events[index])
    }

    /// A command boundary applies before any reply or state is known.
    pub fn insert_command(&mut self, event: u8, action: A) -> Result<(), &'static str> {
        let slot = self.event(event)?;
        if slot.command.is_some() {
            return Err("duplicate command boundary");
        }
        slot.command = Some(action);
        self.count += 1;
        Ok(())
    }

    pub fn command(&self, event: u8) -> Option<A> {
        self.events.get(usize::from(event))?.command
    }

    /// Raw turns are observations without transaction context. Only
    /// unconditional rules can classify them, in their original order.
    #[inline]
    pub fn raw(&self, event: u8, value: u64) -> Option<A> {
        self.events
            .get(usize::from(event))?
            .raw
            .iter()
            .find(|(lo, hi, _)| (*lo..=*hi).contains(&value))
            .map(|(_, _, action)| *action)
    }

    pub fn insert(
        &mut self,
        event: u8,
        value: Option<RangeInclusive<u64>>,
        guards: Vec<G>,
        action: A,
    ) -> Result<(), &'static str> {
        if guards.len() > 14 {
            return Err("transition budget exceeded");
        }
        if value.as_ref().is_some_and(RangeInclusive::is_empty)
            || guards
                .iter()
                .enumerate()
                .any(|(i, g)| guards[..i].contains(g))
        {
            return Err("invalid transition selector");
        }
        let numbered = value.is_some();
        let (lo, hi) = value.map_or((0, u64::MAX), RangeInclusive::into_inner);
        let slot = self.event(event)?;
        if slot.rows.iter().any(|prior| {
            (!prior.numbered || numbered)
                && prior.lo <= lo
                && hi <= prior.hi
                && prior.guards.iter().all(|g| guards.contains(g))
        }) {
            return Err("transition shadowed by an earlier rule");
        }
        if guards.is_empty() {
            slot.raw.push((lo, hi, action));
        }
        slot.rows.push(Rule {
            lo,
            hi,
            numbered,
            guards: guards.into_boxed_slice(),
            action,
        });
        self.count += 1;
        Ok(())
    }

    /// First match wins. A missing value is not zero; only an unnumbered
    /// selector can match it. Guards are tested lazily, in source order.
    #[inline]
    pub fn select(
        &self,
        event: u8,
        value: Option<u64>,
        mut test: impl FnMut(G) -> bool,
    ) -> Option<&A> {
        self.events
            .get(usize::from(event))?
            .rows
            .iter()
            .find(|row| {
                value.map_or(!row.numbered, |v| row.lo <= v && v <= row.hi)
                    && row.guards.iter().copied().all(&mut test)
            })
            .map(|row| &row.action)
    }
}

impl<S: Copy + Eq, C: Copy + Eq, F: Copy + Eq, A: Copy>
    TransitionTable<TransitionGuard<S, C, F>, A>
{
    /// Match the pre-transition state, not the state produced by the selected action.
    /// Absence satisfies neither positive nor negative state guards.
    #[inline]
    pub fn step(
        &self,
        event: u8,
        value: Option<u64>,
        state: Option<S>,
        cause: C,
        gap: bool,
        mut fact: impl FnMut(F) -> bool,
    ) -> Option<A> {
        self.select(event, value, |guard| {
            guard.matches(value, state, cause, gap, &mut fact)
        })
        .copied()
    }
}
