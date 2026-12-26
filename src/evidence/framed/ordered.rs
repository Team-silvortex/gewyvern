//! Pair ordered request/reply groups before applying transaction rules.
//! A truncated group can be missing its first reply just as easily as its
//! last. Keep unanchored edges private until the whole prefix is confirmed.
use super::{InputError, MAX_EVENTS};
use serde::Deserialize;
use std::ops::Range;

/// Advance only through an observed position, returning the earlier ordinals
/// covered by that witness. A stale or out-of-range anchor cannot move the
/// cursor. The caller decides whether a nonempty prefix is allowed.
#[derive(Clone, Copy, Default)]
pub(in crate::evidence) struct Prefix(usize);

impl Prefix {
    pub(in crate::evidence) fn through<T>(
        &mut self,
        issued: &[T],
        at: usize,
    ) -> Option<Range<usize>> {
        if !(self.0..issued.len()).contains(&at) {
            return None;
        }
        let before = self.0..at;
        self.0 = at + 1;
        Some(before)
    }
}

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(in crate::evidence) enum Wire {
    #[default]
    Ordinary,
    Barrier,
    Terminator,
    Anchor,
    Body,
    Close,
}

pub(in crate::evidence) enum Frame {
    Command(Wire),
    Reply {
        to: Option<usize>,
        code: u16,
        closes: bool,
    },
    Disconnect,
}

pub(in crate::evidence) enum Link {
    Pair(usize, usize),
    Missing(usize),
    Unmatched(usize),
    Mismatch(usize),
    Ambiguous(usize),
    InBody(usize),
    NoBody(usize),
    AfterClose(usize),
}

#[derive(Default)]
struct Queue {
    issued: Vec<usize>,
    prefix: Prefix,
    provisional: Vec<(usize, usize)>,
    ambiguous: bool,
    barrier: bool,
    body: Option<usize>,
}

impl Queue {
    fn invalidate(&mut self, emit: &mut impl FnMut(Link)) {
        for (command, reply) in self.provisional.drain(..) {
            emit(Link::Ambiguous(command));
            emit(Link::Ambiguous(reply));
        }
    }

    fn abandon(&mut self, emit: &mut impl FnMut(Link)) {
        self.invalidate(emit);
        for &command in &self.issued[self.prefix.0..] {
            emit(Link::Missing(command));
        }
        self.issued.clear();
        self.prefix = Prefix::default();
    }

    fn command(&mut self, i: usize, wire: Wire, pipelining: bool, emit: &mut impl FnMut(Link)) {
        let terminator = wire == Wire::Terminator;
        if let Some(start) = self.body {
            if !terminator {
                emit(Link::Ambiguous(start));
                emit(Link::InBody(i));
                return;
            }
            self.body = None;
        } else if terminator {
            emit(Link::NoBody(i));
            self.ambiguous = true;
        }
        if self.prefix.0 < self.issued.len() && (!pipelining || terminator || self.barrier) {
            self.abandon(emit);
            self.ambiguous = true;
        }
        if self.prefix.0 == self.issued.len() {
            self.issued.clear();
            self.prefix = Prefix::default();
        }
        self.barrier = wire == Wire::Barrier;
        self.issued.push(i);
    }

    fn reply(
        &mut self,
        i: usize,
        to: Option<usize>,
        closes: bool,
        classify: impl FnOnce(usize) -> Wire,
        emit: &mut impl FnMut(Link),
    ) -> bool {
        let at = to.map_or(Some(self.prefix.0), |id| {
            self.issued.binary_search(&id).ok()
        });
        let Some(before) = at.and_then(|n| self.prefix.through(&self.issued, n)) else {
            if let Some(command) = to {
                if self.provisional.iter().any(|(c, _)| *c == command) {
                    self.invalidate(emit);
                    self.ambiguous = true;
                }
                emit(Link::Mismatch(i));
            } else {
                emit(Link::Unmatched(i));
                if let Some(start) = self.body {
                    emit(Link::Ambiguous(start));
                }
            }
            return closes;
        };
        let command = self.issued[before.end];
        if !before.is_empty() {
            self.invalidate(emit);
            for &skipped in &self.issued[before] {
                emit(Link::Missing(skipped));
            }
        }
        let wire = classify(command);
        if self.ambiguous && (to.is_none() || wire != Wire::Anchor) {
            emit(Link::Ambiguous(command));
            emit(Link::Ambiguous(i));
            return closes;
        }
        self.ambiguous = false;
        if wire == Wire::Body {
            self.body = Some(command);
        }
        if self.prefix.0 == self.issued.len() || to.is_some() || closes {
            for (c, r) in self.provisional.drain(..) {
                emit(Link::Pair(c, r));
            }
            emit(Link::Pair(command, i));
        } else {
            self.provisional.push((command, i));
        }
        closes || wire == Wire::Close
    }
}

pub(in crate::evidence) fn pair<T: Copy>(
    connection: usize,
    events: &[T],
    pipelining: bool,
    decode: impl Fn(T) -> Option<Frame>,
    classify: impl Fn(T, u16) -> Wire,
    mut emit: impl FnMut(Link),
) -> Result<(), InputError> {
    let mut queue = Queue::default();
    let mut closed = false;
    let mut disconnected = false;
    for (i, &event) in events.iter().enumerate() {
        let invalid = InputError::InvalidEvent(connection, i);
        match decode(event) {
            None => return Err(invalid),
            Some(Frame::Reply {
                to: Some(MAX_EVENTS..),
                ..
            }) => return Err(invalid),
            Some(Frame::Disconnect) if !disconnected => {
                closed = true;
                disconnected = true;
            }
            _ if closed => emit(Link::AfterClose(i)),
            Some(Frame::Reply { to, code, closes }) => {
                closed = queue.reply(i, to, closes, |n| classify(events[n], code), &mut emit);
            }
            Some(Frame::Command(wire)) => queue.command(i, wire, pipelining, &mut emit),
            Some(Frame::Disconnect) => emit(Link::AfterClose(i)),
        }
    }
    queue.abandon(&mut emit);
    Ok(())
}
