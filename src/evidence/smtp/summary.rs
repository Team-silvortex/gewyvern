use super::policy::{Flow, Policy};
use super::{ExchangeSummary, Issue, Outcome, RecipientOutcome};
use gewyvern_evidence::machine::settle;
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct Links {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command_event_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_event_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipient_position: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Issue>,
}

impl Links {
    pub(super) fn flag(&mut self, issue: Issue) {
        if !self.issues.contains(&issue) {
            self.issues.push(issue);
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Recipient {
    pub recipient_index: u32,
    pub command_event_index: usize,
    pub reply_event_index: Option<usize>,
    pub smtp_code: Option<u16>,
    pub outcome: RecipientOutcome,
    pub submitted: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Transaction {
    pub connection_index: usize,
    pub mail_event_index: usize,
    pub mail_reply_event_index: Option<usize>,
    pub mail_code: Option<u16>,
    pub recipients: Vec<Recipient>,
    pub data_event_index: Option<usize>,
    pub data_reply_event_index: Option<usize>,
    pub data_code: Option<u16>,
    pub end_of_data_event_index: Option<usize>,
    pub final_reply_event_index: Option<usize>,
    pub final_code: Option<u16>,
    pub reset_event_index: Option<usize>,
    pub outcome: Outcome,
    pub recovered_after_transaction_index: Option<usize>,
}

impl Recipient {
    fn rejected(&self) -> bool {
        matches!(
            self.outcome,
            RecipientOutcome::TemporaryFailure | RecipientOutcome::PermanentFailure
        )
    }
}

impl Transaction {
    pub(super) fn any_accepted(&self) -> bool {
        self.recipients
            .iter()
            .any(|r| r.outcome == RecipientOutcome::Accepted)
    }

    pub(super) fn all_rejected(&self) -> bool {
        !self.recipients.is_empty() && self.recipients.iter().all(Recipient::rejected)
    }
}

impl ExchangeSummary {
    pub(super) fn summarize(&mut self, first: usize, policy: &Policy) {
        // Only the immediately preceding envelope on this connection can be recovered.
        let mut previous = None;
        settle!(policy, self, self.transactions[first..], |index, tx| (tx.outcome, None) => action {
            let submitted = action.flow == Flow::Submitted;
            let mut accepted = 0;
            let mut rejected = 0;
            for r in &mut tx.recipients {
                if r.outcome == RecipientOutcome::Accepted {
                    accepted += 1;
                    r.submitted = submitted;
                }
                rejected += usize::from(r.rejected());
            }
            self.partially_accepted += usize::from(accepted > 0 && rejected > 0);
            self.all_rejected += usize::from(rejected > 0 && rejected == tx.recipients.len());
            if submitted {
                self.submitted_recipients += accepted;
                tx.recovered_after_transaction_index = previous;
                self.recovered += usize::from(previous.is_some());
            }
            previous = (action.flow == Flow::Recoverable).then_some(index);
        });
    }
}
