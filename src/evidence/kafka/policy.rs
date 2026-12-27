use super::{BatchHistory, Request};
use gewyvern_evidence::machine;
use std::collections::BTreeMap;

type AcknowledgedRecords = u64;
type Requests = Vec<Request>;
type Batches = Vec<BatchHistory>;
type ErrorsByCode = BTreeMap<i16, usize>;

machine::policy! {
    fn produce(&self, acks: i16) => (Stage::Produce, None, None) {
        Fact::NoAck => acks == 0, _ => false,
    }

    fn transition(&self, event: Stage, prior: Outcome) => (event, None, Some(prior)) { _ => false }

    fn partition(&self, code: i16) => (Stage::Partition, None, None) {
        Fact::Failed => code != 0, _ => false,
    }

    fn finish(&self, errors: usize, replies: usize, incomplete: bool)
        => (Stage::Finish, Some(errors as u64), None) {
        Fact::Incomplete => incomplete,
        Fact::AllFailed => errors == replies,
        _ => false,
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
    fn missing_partitions_outrank_success_and_failure() {
        for errors in [0, 1, 2] {
            assert_eq!(
                compiled().finish(errors, 2, true).next,
                Some(Outcome::Incomplete)
            );
        }
        assert_eq!(
            compiled().finish(0, 2, false).next,
            Some(Outcome::Acknowledged)
        );
        assert_eq!(
            compiled().finish(2, 2, false).next,
            Some(Outcome::AllErrors)
        );
        assert_eq!(compiled().partition(-1).part, Some(PartitionOutcome::Error));
    }

    #[test]
    fn changing_a_terminal_rule_only_changes_the_request_verdict() {
        let text = include_str!("../../../docs/fixtures/kafka-evidence-produce-synthetic.json");
        let read = |p: &Policy| {
            crate::diagnose_with(text, p)
                .unwrap()
                .exchange_summary
                .unwrap()
        };
        let original = read(compiled());
        assert!(original.partial_success > 0);
        let changed = read(
            &Policy::compile(&SOURCE.replace("next: :partial_success", "next: :incomplete"))
                .unwrap(),
        );
        assert_eq!(changed.partial_success, 0);
        assert_eq!(
            changed.incomplete,
            original.partial_success + original.incomplete
        );
        assert_eq!(changed.acknowledged_records, original.acknowledged_records);
        assert_eq!(changed.partition_errors, original.partition_errors);
        assert_eq!(changed.retries, original.retries);
    }
}
