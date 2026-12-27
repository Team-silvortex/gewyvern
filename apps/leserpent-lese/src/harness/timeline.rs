//! Admission for the anonymous scalar value only. No source records, raw
//! timestamps, run IDs or session objects. Never recompute a clock estimate here.
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct View {
    reported: String,
    overlap_ms: Option<u64>,
    separation_ms: Option<u64>,
    left_gap: Option<String>,
    right_gap: Option<String>,
    clock_b_minus_a_ms: Option<Clock>,
    aligned: String,
    causality: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Clock {
    min: i64,
    max: i64,
    direction: String,
    read_elapsed_ms: u64,
}

pub(super) fn valid(value: &str) -> bool {
    parse(value).is_some()
}

pub(super) fn parse(value: &str) -> Option<View> {
    let view = serde_json::from_str::<View>(value).ok()?;
    valid_fields(&view, value).then_some(view)
}

fn valid_fields(view: &View, value: &str) -> bool {
    // Require explicit nulls and named fields, including on the nested clock.
    if serde_json::to_value(view).ok() != serde_json::from_str(value).ok()
        || view.causality != "not_established"
        || !matches!(
            (view.reported.as_str(), view.overlap_ms, view.separation_ms),
            ("unavailable", None, None)
                | ("overlap", Some(_), None)
                | ("a_before_b" | "b_before_a", None, Some(1..))
        )
    {
        return false;
    }
    for gap in [view.left_gap.as_deref(), view.right_gap.as_deref()]
        .into_iter()
        .flatten()
    {
        match gap {
            // Partial runs can still have a recorded envelope. Absent spans cannot.
            "failed" | "incomplete" | "before_cutoff" => {}
            "no_capture" | "status_only" | "empty_window" if view.reported == "unavailable" => {}
            _ => return false,
        }
    }
    if view.left_gap.is_some() || view.right_gap.is_some() {
        return view.aligned == "unavailable" && view.clock_b_minus_a_ms.is_none();
    }
    if view.reported == "unavailable" {
        return false;
    }
    let Some(clock) = &view.clock_b_minus_a_ms else {
        return matches!(view.aligned.as_str(), "unknown_clock" | "not_distinct");
    };
    matches!(
        view.aligned.as_str(),
        "overlap" | "a_before_b" | "b_before_a" | "ambiguous"
    ) && clock.min <= clock.max
        && clock.read_elapsed_ms <= 8000
        && match clock.direction.as_str() {
            "b_ahead" => clock.min > 0,
            "b_behind" => clock.max < 0,
            "includes_zero" => clock.min <= 0 && clock.max >= 0,
            _ => false,
        }
}

impl View {
    // The planner sees row names, never their values or a suggested program.
    pub(super) fn rows(&self) -> impl Iterator<Item = &'static str> {
        [
            (self.reported != "unavailable").then_some("timeline.recorded"),
            self.clock_b_minus_a_ms.as_ref().map(|_| "timeline.clock"),
            self.left_gap.as_ref().map(|_| "timeline.gap_a"),
            self.right_gap.as_ref().map(|_| "timeline.gap_b"),
        ]
        .into_iter()
        .flatten()
    }

    pub(super) fn row(&self, target: &str) -> Option<String> {
        match target {
            "timeline.recorded" if self.reported != "unavailable" => {
                let ms = self.overlap_ms.or(self.separation_ms)?;
                Some(format!("{}:{ms}", self.reported))
            }
            "timeline.clock" => serde_json::to_string(self.clock_b_minus_a_ms.as_ref()?).ok(),
            "timeline.gap_a" => self.left_gap.clone(),
            "timeline.gap_b" => self.right_gap.clone(),
            _ => None,
        }
    }
}
