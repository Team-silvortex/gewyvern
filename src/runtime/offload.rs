use super::{RejectedFactReason, RuntimeSession};
use crate::ledger::{GroupIssue, GroupKey, group_key, invalid_groups};
use std::collections::BTreeMap;

impl RuntimeSession {
    pub(super) fn offload_export_view(&self) -> Option<Self> {
        if !self.has_udp_offload {
            return None;
        }
        let invalid = invalid_groups(&self.facts);
        if invalid.is_empty() {
            return None;
        }
        let mut view = self.clone();
        view.reject_offload_groups(invalid);
        Some(view)
    }

    pub(super) fn finalize_offload_groups(&mut self) {
        if self.has_udp_offload {
            self.reject_offload_groups(invalid_groups(&self.facts));
        }
    }

    fn reject_offload_groups(&mut self, invalid: BTreeMap<GroupKey, GroupIssue>) {
        if invalid.is_empty() {
            return;
        }
        self.reject_matching(|fact| {
            Some(match invalid.get(&group_key(fact)?)? {
                GroupIssue::Invalid => RejectedFactReason::InvalidUdpOffload,
                GroupIssue::Incomplete => RejectedFactReason::IncompleteUdpOffload,
                GroupIssue::Conflict => RejectedFactReason::ConflictingUdpOffload,
                GroupIssue::Duplicate => RejectedFactReason::DuplicateUdpOffload,
            })
        });
    }
}
