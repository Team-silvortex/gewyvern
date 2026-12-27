//! Bind the submission vocabulary to host facts and report fields, not wire codes.
use super::Transaction;
use gewyvern_evidence::framed::ordered::Wire;
use gewyvern_evidence::machine;

type Transactions = Vec<Transaction>;

#[cfg(test)]
mod tests;

machine::policy! {
    wire;

    fn step(&self, stage: Stage, code: Option<u16>, tx: Option<&Transaction>, gap: bool, cause: Flow)
        => (stage, code.map(u64::from), tx.map(|t| t.outcome), cause, gap) {
        Fact::SeenData => tx.is_some_and(|t| t.data_event_index.is_some()),
        Fact::NoRecipients => tx.is_some_and(|t| t.recipients.is_empty()),
        Fact::UnknownRecipient => tx.is_some_and(|t| {
            t.recipients.iter().any(|r| r.outcome == RecipientOutcome::Unknown)
        }),
        Fact::NoBody => tx.is_some_and(|t| self.raw(Stage::Data, t.data_code).wire != Wire::Body),
        Fact::NoAccepted => tx.is_some_and(|t| !t.any_accepted()),
        Fact::AllRejected => tx.is_some_and(Transaction::all_rejected),
    }
}

impl Policy {
    pub fn reply(&self, code: u16) -> Option<Wire> {
        self.numeric(Stage::Reply, code).map(|r| r.wire)
    }

    pub fn record(&self, totals: &mut Counts, state: Option<Outcome>) -> Option<Label> {
        totals.apply(self.summary(state?, None)).result
    }
}
