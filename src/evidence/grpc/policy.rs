use super::{MessageTotals, Request};
use gewyvern_evidence::machine;
use std::collections::BTreeMap;

type Requests = Vec<Request>;
type ByGrpcStatus = BTreeMap<u8, usize>;
type Http200RpcErrorIndexes = Vec<usize>;
type Client = MessageTotals;
type Server = MessageTotals;
type Unlinked = Vec<super::Unlinked>;

machine::policy! {
    fn finish(&self, code: Option<u8>, ambiguous: bool, response_end: bool, reset: bool)
        => (Stage::Finish, code.map(u64::from), None) {
        Fact::Ambiguous => ambiguous,
        Fact::HasStatus => code.is_some(),
        Fact::ResponseEnd => response_end,
        Fact::Reset => reset,
        _ => false,
    }
    fn messages(&self, stage: Stage, count: usize, client: usize) => (stage, None, None) {
        Fact::Repeated => count > 1,
        Fact::ClientRepeated => client > 1,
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
    fn grpc_status_is_not_a_transport_status() {
        let p = compiled();
        let mut totals = ExchangeSummary::default();
        let action = totals.apply(p.summary(Outcome::StatusError, Some(200)));
        assert_eq!(action.record, Some(Record::Http200Error));
        assert_eq!((totals.status_error, totals.http_200_rpc_errors), (1, 1));
        let changed =
            Policy::compile(&SOURCE.replace("on :summary, 200,", "on :summary, 201,")).unwrap();
        let action = totals.apply(changed.summary(Outcome::StatusError, Some(200)));
        assert_eq!(action.record, Some(Record::Status));
        assert_eq!((totals.status_error, totals.http_200_rpc_errors), (2, 1));
    }

    #[test]
    fn association_precedes_status_and_status_precedes_reset() {
        let p = compiled();
        assert_eq!(
            p.finish(Some(0), true, true, true).next,
            Some(Outcome::Ambiguous)
        );
        assert_eq!(
            p.finish(Some(0), false, true, true).next,
            Some(Outcome::StatusOk)
        );
        assert_eq!(
            p.finish(Some(14), false, true, true).next,
            Some(Outcome::StatusError)
        );
        assert_eq!(
            p.finish(None, false, true, true).next,
            Some(Outcome::MissingStatus)
        );
        assert_eq!(
            p.finish(None, false, false, true).next,
            Some(Outcome::ResetWithoutStatus)
        );
    }
}
