use super::policy::{Flow, Policy};
use super::{ExchangeSummary, Issue, Outcome, RecipientOutcome};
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

impl Transaction {
    pub(super) fn any_accepted(&self) -> bool {
        self.recipients
            .iter()
            .any(|r| r.outcome == RecipientOutcome::Accepted)
    }

    pub(super) fn all_rejected(&self) -> bool {
        !self.recipients.is_empty()
            && self.recipients.iter().all(|r| {
                matches!(
                    r.outcome,
                    RecipientOutcome::TemporaryFailure | RecipientOutcome::PermanentFailure
                )
            })
    }
}

impl ExchangeSummary {
    pub(super) fn summarize(&mut self, policy: &Policy) {
        let mut previous = None;
        for (index, tx) in self.transactions.iter_mut().enumerate() {
            let disposition = policy.summary(tx.outcome, None).flow;
            let mut accepted = 0;
            let mut rejected = 0;
            for recipient in &mut tx.recipients {
                match recipient.outcome {
                    RecipientOutcome::Accepted => {
                        accepted += 1;
                        recipient.submitted = disposition == Flow::Submitted;
                        self.submitted_recipients += usize::from(recipient.submitted);
                    }
                    RecipientOutcome::TemporaryFailure | RecipientOutcome::PermanentFailure => {
                        rejected += 1;
                    }
                    RecipientOutcome::Blocked | RecipientOutcome::Unknown => {}
                }
            }
            self.partially_accepted += usize::from(accepted > 0 && rejected > 0);
            self.all_rejected += usize::from(rejected > 0 && rejected == tx.recipients.len());
            // Recovery means a subsequent, independent submission on this
            // connection. The trace contains no basis for deduplicating mail.
            if disposition == Flow::Submitted
                && let Some((connection, prior)) = previous
                && connection == tx.connection_index
            {
                tx.recovered_after_transaction_index = Some(prior);
                self.recovered += 1;
            }
            previous = (disposition == Flow::Recoverable).then_some((tx.connection_index, index));
        }
    }
}
