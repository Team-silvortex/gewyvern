use super::{Request, Side};
use gewyvern_evidence::machine;

type Requests = Vec<Request>;

machine::policy! {
    fn publish(&self, confirming: bool, confirms: bool, sequenced: bool)
        => (Stage::Publish, None, None) {
        Fact::Unconfirmed => !confirms,
        Fact::Confirming => confirming,
        Fact::Sequenced => sequenced,
        _ => false,
    }
    fn consume(&self, no_wait: bool) => (Stage::Consume, None, None) {
        Fact::NoWait => no_wait, _ => false,
    }
    fn delivery(&self, no_ack: bool) => (Stage::Delivery, None, None) {
        Fact::NoAck => no_ack, _ => false,
    }
    fn settle(&self, stage: Stage, side: Side) => (stage, None, None) {
        Fact::Broker => side == Side::Broker, _ => false,
    }
    fn finish(&self, state: Outcome, closed: bool) => (Stage::Finish, None, Some(state)) {
        Fact::Closed => closed, _ => false,
    }
}

impl Decision {
    pub(super) fn outcome(self) -> Outcome {
        self.next.unwrap_or(Outcome::MissingContext)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_counters_match_the_report() {
        crate::oracle::bank(SOURCE, "tally", ExchangeSummary::apply);
    }

    #[test]
    fn confirmations_and_dispositions_are_distinct() {
        let p = compiled();
        let changed =
            Policy::compile(&SOURCE.replace("next: :publish_nacked", "next: :ambiguous")).unwrap();
        assert_eq!(
            p.settle(Stage::Nack, Side::Broker).outcome(),
            Outcome::PublishNacked
        );
        assert_eq!(
            changed.settle(Stage::Nack, Side::Broker).outcome(),
            Outcome::Ambiguous
        );
        for policy in [p, &changed] {
            assert_eq!(
                policy.settle(Stage::Nack, Side::Client).outcome(),
                Outcome::DeliveryNacked
            );
            assert_eq!(
                policy.settle(Stage::Ack, Side::Broker).outcome(),
                Outcome::Confirmed
            );
            assert_eq!(
                policy.settle(Stage::Ack, Side::Client).outcome(),
                Outcome::DeliveryAcked
            );
        }
    }

    #[test]
    fn retiring_a_channel_only_changes_unsettled_requests() {
        for closed in [false, true] {
            let mut done = Outcome::Confirmed;
            assert!(!compiled().finish(done, closed).project(&mut done));
            assert_eq!(done, Outcome::Confirmed);
            let mut pending = Outcome::Pending;
            assert!(compiled().finish(pending, closed).project(&mut pending));
            assert_eq!(
                pending,
                if closed {
                    Outcome::ClosedUnresolved
                } else {
                    Outcome::Superseded
                }
            );
            assert!(compiled().summary(pending, None).mark.is_some());
        }
    }

    #[test]
    fn channels_keep_publisher_and_consumer_counts_separate() {
        let report = crate::diagnose(include_str!(
            "../../../docs/fixtures/amqp-evidence-channels-synthetic.json"
        ))
        .unwrap();
        let s = report.exchange_summary.unwrap();
        assert_eq!(
            (s.channel_lifetimes, s.confirmed, s.publish_nacked),
            (4, 4, 2)
        );
        assert_eq!(
            (s.delivery_acked, s.delivery_nacked, s.confirmed_returns),
            (3, 0, 1)
        );
        let retired = crate::diagnose(include_str!(
            "../../../docs/fixtures/amqp-evidence-epochs-synthetic.json"
        ))
        .unwrap()
        .exchange_summary
        .unwrap();
        assert_eq!(
            (
                retired.closed_unresolved,
                retired.pending,
                retired.events_with_issues
            ),
            (2, 0, 3)
        );
    }
}
