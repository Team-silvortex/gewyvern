//! Read-only AMQP 0-9-1 evidence from an independent, ordered observer.
//! Broker publisher confirms and client delivery dispositions are separate.
mod channel;
mod input;
mod lane;
mod links;
mod summary;

use super::framed;
pub use super::framed::{InputError, MAX_REPORT_BYTES};
pub use input::{Frame, Marker, Position, Side, Tag};
pub use summary::{Counts, Event, ExchangeSummary, Issue, Operation, Outcome, Request};

const TRACE: &str = "amqp091_exchange_trace";
pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

pub type Observation = framed::EventLog<Event>;

/// Accept only the normalized metadata trace. The built-in AMQP method
/// prefixes do not establish delivery tags, confirm mode or cross-lane order.
pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let rows = framed::trace_rows::<input::Trace>(text, TRACE)?;
    Report::trace(
        "amqp_evidence",
        TRACE,
        rows,
        |connection_index, row, totals, summary| {
            let mut socket = channel::Socket::default();
            let first = summary.requests.len();
            let prior_issues = summary.events_with_issues;
            let events =
                framed::map_events(connection_index, row.events, |event_index, marker| {
                    if marker.channel == 0 || !marker.frame.valid() {
                        return None;
                    }
                    let at = Position {
                        connection_index,
                        event_index,
                    };
                    let mut event = Event {
                        event_index,
                        marker,
                        request_indexes: Vec::with_capacity(1),
                        issues: Vec::new(),
                    };
                    totals.count(event.marker.frame);
                    socket.observe(at, &mut event, summary);
                    summary.events_with_issues += usize::from(!event.issues.is_empty());
                    Some(event)
                })?;
            let outcome = if summary.events_with_issues != prior_issues
                || summary.requests[first..]
                    .iter()
                    .any(|r| r.outcome.unresolved())
            {
                "gaps"
            } else if summary.requests.len() == first {
                if events.is_empty() {
                    "empty"
                } else {
                    "control_only"
                }
            } else {
                "observed"
            };
            Ok(Observation { events, outcome })
        },
        |_, summary| {
            summary.finish();
            summary.requests.len()
        },
    )
}
