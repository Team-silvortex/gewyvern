use super::{Export, Items, Signal, SignalTotals};
use gewyvern_evidence::machine;
use std::collections::BTreeMap;

type Requests = Vec<Export>;
type Unlinked = Vec<super::Unlinked>;
type BySignal = BTreeMap<Signal, SignalTotals>;
type Http200GrpcErrorIndexes = Vec<usize>;
type TransportSuccessWithRejections = Vec<usize>;

machine::policy! {
    fn http(&self, status: Option<u16>) => (Stage::Http, status.map(u64::from), None) { _ => false }
    fn stream(&self, status: Option<u16>, rpc: Option<Option<u8>>, ambiguous: bool, ended: bool, reset: bool)
        => (Stage::Stream, status.map(u64::from), None) or Http {
        Fact::Ambiguous => ambiguous,
        Fact::Unfinished => !ended,
        Fact::Reset => reset,
        Fact::Rpc => rpc.is_some(),
        Fact::RpcError => matches!(rpc, Some(Some(1..))),
        Fact::RpcOk => rpc == Some(Some(0)),
        _ => false,
    }
    fn begin(&self, delivery: Delivery) => (Stage::Begin, None, None) {
        Fact::RpcError => delivery == Delivery::GrpcError,
        Fact::HttpError => delivery == Delivery::HttpError,
        _ => false,
    }
    fn finish(&self, rejected: Items, accepted: Option<Items>) => (Stage::Finish, None, None) {
        Fact::ZeroRejected => rejected.0 == 0,
        Fact::ZeroAccepted => accepted == Some(Items(0)),
        Fact::KnownAccepted => accepted.is_some(),
        _ => false,
    }
}

impl Delivery {
    pub fn http(status: Option<u16>) -> Self {
        compiled().http(status).delivery.unwrap_or(Self::Pending)
    }

    /// None denotes plain HTTP/2; Some(None) is an RPC without an observed status.
    pub fn stream(
        status: Option<u16>,
        rpc: Option<Option<u8>>,
        ambiguous: bool,
        ended: bool,
        reset: bool,
    ) -> Self {
        compiled()
            .stream(status, rpc, ambiguous, ended, reset)
            .delivery
            .unwrap_or(Self::Pending)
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
    fn rpc_status_is_required_only_on_annotated_streams() {
        for (rpc, expected) in [
            (None, Delivery::Success),
            (Some(None), Delivery::MissingGrpcStatus),
            (Some(Some(0)), Delivery::Success),
            (Some(Some(14)), Delivery::GrpcError),
        ] {
            assert_eq!(
                Delivery::stream(Some(200), rpc, false, true, true),
                expected
            );
            assert_eq!(
                Delivery::stream(Some(200), rpc, false, false, true),
                Delivery::Reset
            );
            assert_eq!(
                Delivery::stream(Some(200), rpc, true, true, false),
                Delivery::Ambiguous
            );
        }
        assert_eq!(
            compiled().begin(Delivery::Success).next,
            Some(Outcome::Unknown)
        );
    }

    #[test]
    fn rejected_items_do_not_require_a_narrowing_conversion() {
        let n = Items(1u128 << 64);
        assert_eq!(
            compiled().finish(n, None).next,
            Some(Outcome::RejectionsObserved)
        );
        assert_eq!(
            compiled().finish(n, Some(n)).next,
            Some(Outcome::PartialRejection)
        );
        assert_eq!(
            compiled().finish(n, Some(Items(0))).next,
            Some(Outcome::AllRejected)
        );
        assert_eq!(
            compiled().finish(Items(0), Some(Items(0))).next,
            Some(Outcome::FullSuccess)
        );
        let changed =
            Policy::compile(&SOURCE.replace("next: :rejections_observed", "next: :unknown"))
                .unwrap();
        assert_eq!(changed.finish(n, None).next, Some(Outcome::Unknown));
    }
}
