use super::Request;
use gewyvern_evidence::machine;

type Requests = Vec<Request>;

machine::policy! {
    fn finish(&self, state: State, request_end: bool, response_end: bool, reset: bool)
        => (Stage::Finish, None, Some(state)) {
        Fact::RequestEnd => request_end,
        Fact::ResponseEnd => response_end,
        Fact::Reset => reset,
    }
    fn reuse(&self, state: State) => (Stage::Reuse, None, Some(state)) { _ => false }
    fn peak(&self, peak: usize) => (Stage::Peak, Some(peak as u64), None) { _ => false }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_counters_match_the_report() {
        crate::oracle::bank(SOURCE, "tally", ExchangeSummary::apply);
    }

    #[test]
    fn response_end_does_not_close_the_request_half() {
        let p = compiled();
        let mut state = State::Pending;
        assert!(!p.finish(state, false, true, false).project(&mut state));
        assert!(p.finish(state, false, true, true).project(&mut state));
        assert_eq!(state, State::ResponseEndedThenReset);
        assert!(!p.reuse(state).project(&mut state));
        assert!(
            !p.finish(State::Complete, true, true, true)
                .project(&mut state)
        );
        assert_eq!(p.reuse(State::Pending).next, Some(State::Ambiguous));
        assert_eq!(
            p.finish(State::Pending, true, true, false).next,
            Some(State::Complete)
        );
    }

    #[test]
    fn multiplexing_uses_the_peak_not_the_total_stream_count() {
        let changed = Policy::compile(&SOURCE.replace("on :peak, 2,", "on :peak, 3,")).unwrap();
        let mut totals = ExchangeSummary::default();
        totals.apply(compiled().peak(1));
        totals.apply(changed.peak(2));
        assert_eq!(totals.multiplexed_connections, 0);
        totals.apply(compiled().peak(2));
        assert_eq!(totals.multiplexed_connections, 1);
    }

    #[test]
    fn ordered_trace_counts_each_stream_only_once() {
        let s = crate::diagnose(include_str!(
            "../../../docs/fixtures/http2-evidence-ordered-synthetic.json"
        ))
        .unwrap()
        .exchange_summary
        .unwrap();
        assert_eq!(
            (s.requests.len(), s.complete, s.reset, s.pending),
            (3, 2, 1, 0)
        );
        assert_eq!((s.multiplexed_connections, s.peak_open_requests), (1, 2));
        let unresolved = crate::diagnose(include_str!(
            "../../../docs/fixtures/http2-evidence-unresolved-synthetic.json"
        ))
        .unwrap()
        .exchange_summary
        .unwrap();
        assert_eq!((unresolved.pending, unresolved.association_issues), (1, 2));
    }
}
