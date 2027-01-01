//! Independent client counts do not identify individual requests or capture loss.
use crate::Assessment;
use serde::Serialize;
use std::cmp::Ordering;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CompletionRelation {
    Equal,
    ClientHigher,
    ObservedHigher,
}

#[derive(Debug, Serialize)]
pub struct CompletionCheck {
    pub client_completed: u64,
    pub observed_completed: u64,
    pub relation: CompletionRelation,
    pub absolute_difference: u64,
    #[serde(skip)]
    before_check: Assessment,
}

impl CompletionCheck {
    pub(crate) fn before_check(&self) -> Assessment {
        self.before_check
    }

    /// Replace a comparison on the same decoded window. A stale mismatch
    /// is not an evidence gap; a gap already present before the check is.
    pub fn replace(
        slot: &mut Option<Self>,
        client_completed: u64,
        observed_completed: u64,
        assessment: &mut Assessment,
    ) {
        if let Some(previous) = slot.take() {
            *assessment = previous.before_check;
        }
        *slot = Some(Self::compare(
            client_completed,
            observed_completed,
            assessment,
        ));
    }

    /// Each reader supplies its own validated population. Never upgrade an
    /// assessment, or change the collector's coverage to explain a difference.
    pub fn compare(
        client_completed: u64,
        observed_completed: u64,
        assessment: &mut Assessment,
    ) -> Self {
        let before_check = *assessment;
        let relation = match client_completed.cmp(&observed_completed) {
            Ordering::Equal => CompletionRelation::Equal,
            Ordering::Greater => CompletionRelation::ClientHigher,
            Ordering::Less => CompletionRelation::ObservedHigher,
        };
        if relation != CompletionRelation::Equal {
            *assessment = Assessment::Gaps;
        }
        Self {
            client_completed,
            observed_completed,
            relation,
            absolute_difference: client_completed.abs_diff(observed_completed),
            before_check,
        }
    }
}

/// Give a second population its own JSON and Rust field names without
/// extending every report or re-reading its source. The reader chooses the
/// observed count only after validating that its source supports that unit.
#[macro_export]
macro_rules! count_report {
    ($report:ty => $output:ident { $field:ident: $check:ident { $client:ident, $observed:ident } }) => {
        #[derive(Debug, ::serde::Serialize)]
        pub struct $check {
            pub $client: u64,
            pub $observed: u64,
            pub relation: $crate::CompletionRelation,
            pub absolute_difference: u64,
        }

        #[derive(Debug, ::serde::Serialize)]
        pub struct $output {
            #[serde(flatten)]
            pub report: $report,
            pub $field: $check,
        }

        impl $output {
            fn compare(mut report: $report, $client: u64, observed: usize) -> Self {
                let check = $crate::CompletionCheck::compare(
                    $client,
                    observed as u64,
                    &mut report.assessment,
                );
                Self {
                    report,
                    $field: $check {
                        $client,
                        $observed: check.observed_completed,
                        relation: check.relation,
                        absolute_difference: check.absolute_difference,
                    },
                }
            }
        }
    };
}
