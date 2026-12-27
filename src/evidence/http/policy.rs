use gewyvern_evidence::machine;
use std::collections::BTreeMap;

type ByStatus = BTreeMap<u16, usize>;

machine::policy! {
    fn status(&self, stage: Stage, code: u16) => (stage, Some(code.into()), None) { _ => false }
    fn finish(&self, outcome: &str) => (Stage::Finish, None, None) {
        Fact::VerifiedPrefix => outcome == "verified_prefix",
        Fact::NotHttp11 => outcome == "not_http11",
        Fact::Framed => outcome == "framed",
        Fact::CloseDelimited => outcome == "close_delimited",
    }
}

impl Policy {
    pub(super) fn gap(&self, outcome: &str) -> bool {
        let mut coverage = Coverage::default();
        self.finish(outcome).project(&mut coverage);
        self.summary(coverage, None).mark.is_some()
    }
}

impl ResponseCounts {
    pub(super) fn record(&mut self, stage: Stage, code: u16) {
        self.apply(compiled().status(stage, code));
        *self.by_status.entry(code).or_default() += 1;
    }

    pub(super) fn response(&mut self, code: u16) {
        self.record(Stage::Response, code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_counters_match_the_report() {
        crate::oracle::bank(SOURCE, "tally", ResponseCounts::apply);
    }

    #[test]
    fn prefixes_and_framed_statuses_have_separate_populations() {
        let mut counts = ResponseCounts::default();
        for code in [100, 101, 200, 599] {
            counts.record(Stage::Prefix, code);
        }
        for code in [100, 102, 199, 200, 599] {
            counts.response(code);
        }
        assert_eq!(counts.verified_prefixes, 4);
        assert_eq!(counts.interim_responses, 3);
        assert_eq!(counts.final_responses, 2);
        assert_eq!(counts.by_status[&200], 2);
    }

    #[test]
    fn the_coverage_rule_does_not_change_the_decoder() {
        let p = Policy::compile(&SOURCE.replace("next: :delimited", "next: :unresolved")).unwrap();
        assert!(!compiled().gap("close_delimited"));
        assert!(p.gap("close_delimited"));
        for outcome in [
            "awaiting_final",
            "reset_before_eof",
            "read_failure",
            "unknown",
        ] {
            assert!(p.gap(outcome));
        }
        assert!(!p.gap("framed"));
    }

    #[test]
    fn retained_sequences_include_interim_headers_but_not_prefixes() {
        let r = crate::diagnose(include_str!(
            "../../../docs/fixtures/http-evidence-sequence-synthetic.json"
        ))
        .unwrap();
        assert_eq!(
            (r.verified_prefixes, r.interim_responses, r.final_responses),
            (0, 2, 4)
        );
        assert_eq!(
            (r.by_status[&100], r.by_status[&103], r.by_status[&503]),
            (1, 1, 1)
        );
        assert_eq!(r.assessment, gewyvern_evidence::Assessment::Gaps);
    }
}
