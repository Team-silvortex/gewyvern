use super::Mode;
use gewyvern_evidence::machine;

machine::policy! {
    fn finish(&self, failed: bool, ready: bool, needs_sync: bool, unanswered: bool)
        => (Stage::Finish, None, None) {
        Fact::Failed => failed,
        Fact::Ready => ready,
        Fact::NeedsSync => needs_sync,
        Fact::Unanswered => unanswered,
    }
}

impl Policy {
    pub(super) fn recovery(&self, status: Status, mode: Mode) -> Decision {
        self.summary(status, Some(u64::from(mode == Mode::Extended)))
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
    fn a_pending_tail_is_not_a_skip_until_ready() {
        let p = compiled();
        for (ready, needs_sync, status, disposition) in [
            (
                false,
                true,
                Status::ErrorAwaitingSync,
                Disposition::UnansweredAfterError,
            ),
            (
                false,
                false,
                Status::ErrorAwaitingReady,
                Disposition::UnansweredAfterError,
            ),
            (
                true,
                false,
                Status::ErrorReady,
                Disposition::InferredSkipped,
            ),
        ] {
            assert_eq!(p.finish(true, ready, needs_sync, true).next, Some(status));
            assert_eq!(
                p.recovery(status, Mode::Extended).remaining,
                Some(disposition)
            );
            assert_eq!(p.recovery(status, Mode::Simple).remaining, None);
        }
    }

    #[test]
    fn a_more_conservative_tail_rule_preserves_error_counts() {
        let p = Policy::compile(&SOURCE.replace(
            "remaining: :inferred_skipped",
            "remaining: :unanswered_after_error",
        ))
        .unwrap();
        let mut summary = ExchangeSummary::default();
        let action = summary.apply(p.recovery(Status::ErrorReady, Mode::Extended));
        assert_eq!(action.remaining, Some(Disposition::UnansweredAfterError));
        assert_eq!(summary.errors_with_sync_and_ready, 1);
    }

    #[test]
    fn recovery_and_truncated_cycles_have_different_tail_evidence() {
        let read = |text| crate::diagnose(text).unwrap().exchange_summary.unwrap();
        let s = read(include_str!(
            "../../../docs/fixtures/postgres-evidence-recovery-synthetic.json"
        ));
        assert_eq!((s.cycles, s.syncs, s.syncs_with_ready), (7, 5, 5));
        assert_eq!(
            (
                s.errors_with_sync_and_ready,
                s.inferred_skipped,
                s.open_cycles
            ),
            (3, 2, 0)
        );
        let s = read(include_str!(
            "../../../docs/fixtures/postgres-evidence-pending-synthetic.json"
        ));
        assert_eq!(
            (
                s.errors_without_sync,
                s.errors_awaiting_ready,
                s.inferred_skipped
            ),
            (1, 1, 0)
        );
    }
}
