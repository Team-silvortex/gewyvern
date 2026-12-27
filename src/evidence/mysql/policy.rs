use super::{Request, Status};
use gewyvern_evidence::machine;
use std::collections::BTreeMap;

type ByRequest = BTreeMap<Request, usize>;

machine::policy! {
    fn request(&self, request: Request) => (Stage::Request, None, None) {
        Fact::Close => request == Request::StmtClose,
        Fact::LongData => request == Request::StmtSendLongData,
        _ => false,
    }
    fn finish(&self, failed: bool) => (Stage::Finish, None, None) {
        Fact::Failed => failed, _ => false,
    }
    fn sets(&self, sets: usize) => (Stage::Sets, Some(sets as u64), None) { _ => false }
    fn sample(&self, stage: Stage, current: bool, previous: Option<bool>) => (stage, None, None) {
        Fact::Enabled => current,
        Fact::PreviousOn => previous == Some(true),
        Fact::PreviousOff => previous == Some(false),
        _ => false,
    }
}

impl ExchangeSummary {
    pub(super) fn status(&mut self, current: Status, previous: Option<Status>) {
        self.status_samples += 1;
        self.apply(compiled().sample(
            Stage::Transaction,
            current.in_trans,
            previous.map(|p| p.in_trans),
        ));
        self.apply(compiled().sample(
            Stage::Autocommit,
            current.autocommit,
            previous.map(|p| p.autocommit),
        ));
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
    fn open_failed_and_complete_parts_are_not_interchangeable() {
        let p = compiled();
        let mut totals = ExchangeSummary::default();
        for state in [Outcome::Pending, Outcome::Error, Outcome::Completed] {
            totals.apply(p.summary(state, Some(2)));
        }
        totals.apply(p.sets(1));
        assert_eq!(totals.multi_part_commands, 3);
        assert_eq!(totals.errors_after_more, 1);
        assert_eq!(totals.open_commands, 1);
        assert_eq!(totals.multi_result_set_commands, 0);
        let changed = Policy::compile(&SOURCE.replace("on :sets, 2,", "on :sets, 3,")).unwrap();
        totals.apply(changed.sets(2));
        assert_eq!(totals.multi_result_set_commands, 0);
        totals.apply(p.sets(2));
        assert_eq!(totals.multi_result_set_commands, 1);
    }

    #[test]
    fn first_status_is_a_baseline_not_an_edge() {
        let mut totals = ExchangeSummary::default();
        let mut last = None;
        for flag in [true, true, false, true] {
            let current = Status {
                event_index: totals.status_samples,
                in_trans: flag,
                autocommit: !flag,
                more_results: false,
            };
            totals.status(current, last);
            last = Some(current);
        }
        assert_eq!(
            (totals.entered_transaction, totals.left_transaction),
            (1, 1)
        );
        assert_eq!((totals.in_trans_samples, totals.autocommit_samples), (3, 1));
        assert_eq!(totals.autocommit_changes, 2);
    }

    #[test]
    fn multiple_parts_are_not_necessarily_multiple_result_sets() {
        let s = crate::diagnose(include_str!(
            "../../../docs/fixtures/mysql-evidence-multiple-synthetic.json"
        ))
        .unwrap()
        .exchange_summary
        .unwrap();
        assert_eq!(
            (
                s.commands,
                s.multi_part_commands,
                s.multi_result_set_commands
            ),
            (5, 3, 2)
        );
        assert_eq!(
            (s.status_samples, s.entered_transaction, s.left_transaction),
            (7, 0, 1)
        );
        let pending = crate::diagnose(include_str!(
            "../../../docs/fixtures/mysql-evidence-pending-synthetic.json"
        ))
        .unwrap()
        .exchange_summary
        .unwrap();
        assert_eq!(
            (pending.open_commands, pending.errors_with_next_status),
            (3, 1)
        );
    }
}
