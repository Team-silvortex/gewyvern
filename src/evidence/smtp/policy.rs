//! Bind the submission vocabulary to host facts and report fields, not wire codes.
use super::super::framed::ordered::Wire;
use super::super::machine;
use super::Transaction;

type Transactions = Vec<Transaction>;

#[cfg(test)]
mod tests;

machine::policy!(submission, "smtp_submission", Flow);

impl Policy {
    pub fn reply(&self, code: u16) -> Option<Wire> {
        self.0.raw(Stage::Reply.into(), code.into()).map(|r| r.wire)
    }

    pub fn record(&self, totals: &mut Counts, state: Option<Outcome>) -> Option<Label> {
        let action = self.summary(state?, None);
        action.count.increment(totals);
        action.result
    }

    #[inline]
    pub fn step(
        &self,
        stage: Stage,
        code: Option<u16>,
        tx: Option<&Transaction>,
        gap: bool,
        cause: Flow,
    ) -> Decision {
        let state = tx.map(|t| t.outcome);
        let fact = |key| {
            tx.is_some_and(|t| match key {
                Fact::SeenData => t.data_event_index.is_some(),
                Fact::NoRecipients => t.recipients.is_empty(),
                Fact::UnknownRecipient => t
                    .recipients
                    .iter()
                    .any(|r| r.outcome == RecipientOutcome::Unknown),
                Fact::NoBody => self.raw(Stage::Data, t.data_code).wire != Wire::Body,
                Fact::NoAccepted => !t.any_accepted(),
                Fact::AllRejected => t.all_rejected(),
            })
        };
        self.0
            .step(stage.into(), code.map(u64::from), state, cause, gap, fact)
            .unwrap_or_default()
    }
}
