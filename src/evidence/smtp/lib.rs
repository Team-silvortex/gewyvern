//! SMTP submission evidence. Captured DATA turns have no envelope metadata;
//! only a separate ordered trace can associate recipients with a submission.
mod capture;
mod exchange;
mod input;
mod policy;
mod summary;
mod turns;

use gewyvern_evidence::framed::{self, Connection};
pub use gewyvern_evidence::framed::{InputError, MAX_REPORT_BYTES};
pub use gewyvern_evidence::{CompletionCheck, CompletionRelation};
pub use input::{Frame, Phase, Turn};
pub use policy::{Counts, ExchangeSummary, Issue, Outcome, RecipientOutcome};
use serde::Serialize;
pub use summary::{Links, Recipient, Transaction};

const KIND: &str = "smtp_evidence";
const BACKEND: &str = "smtp_data_turns";
const TRACE: &str = "smtp_exchange_trace";
pub type Report = framed::Report<Counts, Observation, ExchangeSummary>;

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Event {
    Captured {
        event_index: usize,
        #[serde(flatten)]
        turn: Turn,
    },
    Exchange {
        event_index: usize,
        #[serde(flatten)]
        frame: Frame,
        #[serde(flatten)]
        links: Links,
    },
}

#[derive(Debug, Serialize)]
pub struct Observation {
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipelining: Option<bool>,
    pub events: Vec<Event>,
}

impl Connection for Observation {
    fn outcome(&self) -> &str {
        &self.outcome
    }
}

pub fn diagnose(text: &str) -> Result<Report, InputError> {
    let policy = policy::compiled();
    match framed::source_kind(text)?.as_str() {
        BACKEND => capture::diagnose(text, policy),
        TRACE => exchange::diagnose(framed::trace_rows(text, TRACE)?, policy),
        _ => Err(InputError::InvalidReport),
    }
}

/// Both sources establish terminal DATA attempts, not every MAIL envelope.
/// A refusal before the body counts once. A 354 needs a post-dot result.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    let mut report = diagnose(text)?;
    let t = &report.totals;
    let observed = t.data_temporary_failures
        + t.data_permanent_failures
        + t.accepted
        + t.final_temporary_failures
        + t.final_permanent_failures;
    report.completion_check = Some(CompletionCheck::compare(
        client_completed,
        observed as u64,
        &mut report.assessment,
    ));
    Ok(report)
}

gewyvern_evidence::count_report!(Report => MessageAcceptanceReport {
    message_acceptance_check: MessageAcceptanceCheck { client_accepted_messages, observed_accepted_messages }
});

/// Use only validated post-dot acceptances, not raw 250 codes or RCPT slots.
pub fn compare_accepted_messages(
    report: Report,
    client_accepted_messages: u64,
) -> Result<MessageAcceptanceReport, InputError> {
    let observed = report.totals.accepted;
    Ok(MessageAcceptanceReport::compare(
        report,
        client_accepted_messages,
        observed,
    ))
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
