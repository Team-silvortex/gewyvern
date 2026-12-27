use super::policy::{Policy, Stage};
use super::{BACKEND, Event, InputError, KIND, Observation, Phase, Report, Turn};
use gewyvern_evidence::framed::ordered::Wire;
use gewyvern_evidence::framed::{Capture, map_events};
use gewyvern_evidence::machine;
use gewyvern_evidence::observations::bounded;
use gewyvern_evidence::tcp::{BIDIRECTIONAL, MAP_CAPACITY, Sockets};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    socket_cookie: String,
    local_port: u16,
    outcome: String,
    #[serde(deserialize_with = "bounded::<_, _, 20>")]
    events: Vec<Turn>,
}

pub(super) fn diagnose(text: &str, policy: &Policy) -> Result<Report, InputError> {
    let (capture, rows) = Capture::directional::<Row>(text, BACKEND, BIDIRECTIONAL)?;
    let mut sockets = Sockets::default();
    let mut slots = rows.len();
    Report::captured(
        KIND,
        capture,
        rows,
        |i, row, totals| {
            slots += usize::from(row.outcome != "missing_direction");
            if slots > MAP_CAPACITY * 2
                || sockets
                    .register(&row.socket_cookie, row.local_port)
                    .is_none()
            {
                return Err(InputError::InvalidConnection(i));
            }
            let mut body = false;
            let mut closing = false;
            // The 20 server slots include a greeting and at least one successful
            // MAIL and RCPT before each body. Those replies aren't exported.
            let mut replies = 1 + row.events.len();
            let events = map_events(i, row.events, |j, turn| {
                let stage = match turn.phase {
                    Phase::DataCommand => Stage::Data,
                    Phase::EndOfData => Stage::EndOfData,
                };
                let classified = policy.raw(stage, Some(turn.smtp_code));
                if closing
                    || (policy.command(stage).wire == Wire::Terminator) != body
                    || policy.record(totals, classified.next)
                        != Some(machine::name(&turn.result).ok()?)
                {
                    return None;
                }
                closing = policy.reply(turn.smtp_code)? == Wire::Close;
                body = classified.wire == Wire::Body;
                replies += 2 * usize::from(body);
                Some(Event::Captured {
                    event_index: j,
                    turn,
                })
            })?;
            let consistent = match row.outcome.as_str() {
                "framed" => !body,
                "awaiting_command_reply" => !body && !closing,
                "awaiting_body_end" => {
                    totals.awaiting_body_end += 1;
                    body
                }
                "awaiting_final_reply" => {
                    totals.awaiting_final_reply += 1;
                    body
                }
                "missing_direction"
                | "awaiting_greeting"
                | "unsupported_greeting"
                | "ambiguous_turn"
                | "unsupported_command"
                | "unexpected_reply"
                | "unexpected_after_close"
                | "unmatched_reply"
                | "conflicting"
                | "sequence_discontinuity"
                | "malformed_line"
                | "limit_reached"
                | "segment_budget_exhausted"
                | "read_failure"
                | "partial_line"
                | "invalid_map_record" => events.is_empty(),
                _ => false,
            };
            if !consistent || replies > 20 {
                return Err(InputError::InvalidConnection(i));
            }
            Ok(Observation {
                outcome: row.outcome,
                pipelining: None,
                events,
            })
        },
        |_, rows| rows.iter().map(|r| r.events.len()).sum(),
    )
}
