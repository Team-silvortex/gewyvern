use gewyvern_evidence::machine;
use std::collections::BTreeMap;

type HeaderRcodeCounts = BTreeMap<u8, usize>;

machine::policy! {
    fn message(&self, response: bool, truncated: bool) => (Stage::Message, None, None) {
        Fact::Response => response, Fact::Truncated => truncated, _ => false,
    }
    fn finish(&self, query: bool, response: bool, repeated: bool) => (Stage::Finish, None, None) {
        Fact::Query => query, Fact::Response => response, Fact::Repeated => repeated, _ => false,
    }
    fn compare(&self, mismatch: bool, reversed: bool) => (Stage::Compare, None, Some(Pairing::Candidate)) {
        Fact::Mismatch => mismatch, Fact::Reversed => reversed, _ => false,
    }
}

impl Gaps {
    pub(super) fn compare(&mut self, mismatch: bool, reversed: bool) -> Option<GapReason> {
        let mut state = Pairing::Candidate;
        compiled().compare(mismatch, reversed).project(&mut state);
        self.apply(compiled().summary(state, None)).reason
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_counters_match_the_report() {
        crate::oracle::bank(SOURCE, "count", Messages::apply);
        crate::oracle::bank(SOURCE, "extra", Messages::apply);
        crate::oracle::bank(SOURCE, "tally", Gaps::apply);
    }

    #[test]
    fn repeated_ids_never_supply_a_candidate() {
        let p = compiled();
        for (query, response) in [(true, true), (false, true), (true, false)] {
            assert_eq!(
                p.finish(query, response, true).next,
                Some(Pairing::AmbiguousId)
            );
        }
        assert_eq!(p.finish(true, true, false).next, Some(Pairing::Candidate));
        let changed =
            Policy::compile(&SOURCE.replace("next: :candidate", "next: :ambiguous_id")).unwrap();
        assert_eq!(
            changed.finish(true, true, false).next,
            Some(Pairing::AmbiguousId)
        );
    }

    #[test]
    fn question_mismatch_precedes_observed_order_and_counts_once() {
        let mut gaps = Gaps::default();
        assert_eq!(gaps.compare(true, true), Some(GapReason::QuestionMismatch));
        assert_eq!(gaps.compare(false, true), Some(GapReason::ReversedPair));
        assert_eq!(gaps.compare(false, false), None);
        assert_eq!(gaps.question_mismatch, 1);
    }

    #[test]
    fn tcp_only_never_establishes_a_retry() {
        let text = include_str!("../../../docs/fixtures/dns-evidence-tcp-synthetic.json");
        let report = crate::read(
            None::<crate::UdpWindow<std::iter::Empty<Option<crate::Packet>>>>,
            Some(text),
            None,
        )
        .unwrap();
        assert_eq!(report.tcp_retry, "not_established");
        let tcp = report.tcp.unwrap();
        assert_eq!(
            (
                tcp.messages.queries,
                tcp.messages.responses,
                tcp.candidate_pairs
            ),
            (2, 2, 2)
        );
        assert_eq!(tcp.messages.header_rcode_counts[&3], 1);
    }
}
