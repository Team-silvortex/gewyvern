//! Read-only AMQP 0-9-1 evidence from an independent, ordered observer.
//! Broker publisher confirms and client delivery dispositions are separate.
mod channel;
mod input;
mod lane;
mod links;
mod policy;
mod summary;

use gewyvern_evidence::framed;
pub use gewyvern_evidence::framed::{InputError, MAX_REPORT_BYTES};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
pub use input::{Frame, Marker, Position, Side, Tag};
pub use policy::{ExchangeSummary, Outcome};
pub use summary::{Counts, Event, Issue, Operation, Request};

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
            let unresolved = summary.settle(first);
            let outcome = if summary.events_with_issues != prior_issues || unresolved {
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
        |_, summary| summary.requests.len(),
    )
}

/// Count publishes with a linked broker ACK or NACK, not method frames.
/// A return by itself does not settle a publish.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    diagnose(text)?.compare_ordered(client_completed, |s, _| s.confirmed + s.publish_nacked)
}

gewyvern_evidence::count_report!(Report => DeliverySettlementReport {
    delivery_settlement_check: DeliverySettlementCheck { client_settled_deliveries, observed_settled_deliveries }
});

/// A manual client disposition is independent of a publisher confirm, even
/// with the same channel and tag. Each delivery counts once, including rejects.
pub fn compare_settled_deliveries(
    report: Report,
    client_settled_deliveries: u64,
) -> Result<DeliverySettlementReport, InputError> {
    let s = report.ordered_summary()?;
    let observed = s.delivery_acked + s.delivery_nacked + s.rejected;
    Ok(DeliverySettlementReport::compare(
        report,
        client_settled_deliveries,
        observed,
    ))
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
