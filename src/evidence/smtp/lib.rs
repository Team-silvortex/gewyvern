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

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
