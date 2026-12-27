//! First/last timestamps describe a retained envelope, never continuous coverage.
use super::{CaptureState, MAX_TIMESTAMP_MS, Source, Status, session::SessionStatus};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ClockSample {
    pub first_ms: u64,
    pub last_ms: u64,
}

pub(super) struct ReadWindow {
    pub elapsed_ms: u64,
    pub left: ClockSample,
    pub right: ClockSample,
}

#[derive(Debug, Serialize)]
pub struct Timeline {
    pub reported: Relation,
    pub overlap_ms: Option<u64>,
    pub separation_ms: Option<u64>,
    pub left_gap: Option<Gap>,
    pub right_gap: Option<Gap>,
    pub clock_b_minus_a_ms: Option<ClockBounds>,
    pub aligned: Relation,
    pub causality: &'static str,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Unavailable,
    Overlap,
    ABeforeB,
    BBeforeA,
    NotDistinct,
    UnknownClock,
    Ambiguous,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    NoCapture,
    Failed,
    Incomplete,
    BeforeCutoff,
    StatusOnly,
    EmptyWindow,
}

#[derive(Debug, Serialize)]
pub struct ClockBounds {
    pub min: i64,
    pub max: i64,
    pub direction: ClockDirection,
    pub read_elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockDirection {
    BAhead,
    BBehind,
    IncludesZero,
}

fn span(source: &Source) -> Option<(u64, u64)> {
    let facts = source.capture.as_ref()?.facts.as_ref()?;
    facts.first_ms.zip(facts.last_ms)
}

fn gap(source: &Source) -> Option<Gap> {
    let Some(capture) = &source.capture else {
        return Some(Gap::NoCapture);
    };
    match source.status {
        Status::Failed => Some(Gap::Failed),
        Status::Incomplete => Some(Gap::Incomplete),
        _ if capture.before_cutoff == Some(true) => Some(Gap::BeforeCutoff),
        _ if capture.facts.is_none() => Some(Gap::StatusOnly),
        _ if span(source).is_none() => Some(Gap::EmptyWindow),
        _ => None,
    }
}

impl ClockSample {
    fn valid(self, source: &Source, elapsed: u64) -> bool {
        source.session == Some(SessionStatus::Observed)
            && source
                .capture
                .as_ref()
                .is_some_and(|o| o.state == CaptureState::Running)
            && self.last_ms <= MAX_TIMESTAMP_MS
            && self.first_ms <= self.last_ms
            && self.last_ms - self.first_ms <= elapsed + 1
            && span(source).is_none_or(|(_, end)| end <= self.first_ms)
    }
}

impl ReadWindow {
    fn bounds(self, a: &Source, b: &Source) -> Option<ClockBounds> {
        let Self {
            left,
            right,
            elapsed_ms,
        } = self;
        if elapsed_ms > 8000 || !left.valid(a, elapsed_ms) || !right.valid(b, elapsed_ms) {
            return None;
        }
        // Both collector clocks were sampled twice inside one observer interval.
        // Intersect the possible offsets without assuming symmetric transport or
        // synchronized requests. Allow for integer truncation of time and duration.
        let margin = elapsed_ms as i64 + 2;
        let min = right.last_ms as i64 - left.first_ms as i64 - margin;
        let max = right.first_ms as i64 - left.last_ms as i64 + margin;
        Some(ClockBounds::new(min, max, elapsed_ms))
    }
}

impl ClockBounds {
    pub(super) fn new(min: i64, max: i64, read_elapsed_ms: u64) -> Self {
        let direction = if min > 0 {
            ClockDirection::BAhead
        } else if max < 0 {
            ClockDirection::BBehind
        } else {
            ClockDirection::IncludesZero
        };
        Self {
            min,
            max,
            direction,
            read_elapsed_ms,
        }
    }

    pub(super) fn relation(&self, (a0, a1): (u64, u64), (b0, b1): (u64, u64)) -> Relation {
        let lower = b0 as i64 - a1 as i64;
        let upper = b1 as i64 - a0 as i64;
        if self.max < lower {
            Relation::ABeforeB
        } else if self.min > upper {
            Relation::BBeforeA
        } else if self.min >= lower && self.max <= upper {
            Relation::Overlap
        } else {
            Relation::Ambiguous
        }
    }
}

impl Timeline {
    pub(super) fn new(a: &Source, b: &Source, window: Option<ReadWindow>) -> Self {
        let mut timeline = Self {
            reported: Relation::Unavailable,
            overlap_ms: None,
            separation_ms: None,
            left_gap: gap(a),
            right_gap: gap(b),
            clock_b_minus_a_ms: None,
            aligned: Relation::Unavailable,
            causality: "not_established",
        };
        let (Some((a0, a1)), Some((b0, b1))) = (span(a), span(b)) else {
            return timeline;
        };
        timeline.reported = if a1 < b0 {
            timeline.separation_ms = Some(b0 - a1);
            Relation::ABeforeB
        } else if b1 < a0 {
            timeline.separation_ms = Some(a0 - b1);
            Relation::BBeforeA
        } else {
            timeline.overlap_ms = Some(a1.min(b1) - a0.max(b0));
            Relation::Overlap
        };
        if timeline.left_gap.is_some() || timeline.right_gap.is_some() {
            return timeline;
        }
        if (a.authority == b.authority && a.runtime == b.runtime) || a.capture == b.capture {
            timeline.aligned = Relation::NotDistinct;
            return timeline;
        }
        let Some(clock) = window.and_then(|w| w.bounds(a, b)) else {
            timeline.aligned = Relation::UnknownClock;
            return timeline;
        };
        // B is translated by minus its offset. Only report a relation that
        // holds for the entire interval, conditional on stable clock rates.
        timeline.aligned = clock.relation((a0, a1), (b0, b1));
        timeline.clock_b_minus_a_ms = Some(clock);
        timeline
    }
}
