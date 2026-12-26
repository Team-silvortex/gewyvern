use crate::live_capture::mysql::SQLSTATES;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub events: usize,
    pub command_ok: usize,
    pub rows: usize,
    pub result_sets: usize,
    pub errors: usize,
    pub errors_by_sqlstate: BTreeMap<String, usize>,
    pub errors_with_later_success: usize,
    #[serde(flatten)]
    pub backend: Option<BackendCounts>,
}

#[derive(Debug, Default, Serialize)]
pub struct BackendCounts {
    pub auth_ok: usize,
    pub authentication_errors: usize,
    pub null_rows: usize,
    pub empty_rows: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Authentication,
    Command,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Status {
    pub event_index: usize,
    pub in_trans: bool,
    pub autocommit: bool,
    pub more_results: bool,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Position {
    pub request_index: usize,
    pub part_index: usize,
}

#[derive(Debug, Serialize)]
pub struct ErrorLink {
    pub event_index: usize,
    #[serde(flatten)]
    pub position: Option<Position>,
    pub phase: Phase,
    pub errno: u16,
    pub sqlstate_bucket: String,
    pub previous_status: Option<Status>,
    pub next_status: Option<Status>,
    pub next_success_index: Option<usize>,
}

#[derive(Debug, Default, Serialize)]
pub struct Links {
    pub errors: Vec<ErrorLink>,
    pub last_observed_status: Option<Status>,
    #[serde(skip)]
    awaiting_status: usize,
    #[serde(skip)]
    awaiting_success: usize,
}

impl Links {
    pub(super) fn error(
        &mut self,
        i: usize,
        phase: Phase,
        position: Option<Position>,
        errno: u16,
        bucket: &str,
        counts: &mut Counts,
    ) -> Result<(), usize> {
        if errno == 0 || !SQLSTATES.contains(&bucket) {
            return Err(i);
        }
        counts.errors += 1;
        *counts.errors_by_sqlstate.entry(bucket.into()).or_default() += 1;
        self.errors.push(ErrorLink {
            event_index: i,
            position,
            phase,
            errno,
            sqlstate_bucket: bucket.into(),
            previous_status: self.last_observed_status,
            next_status: None,
            next_success_index: None,
        });
        Ok(())
    }

    // A prepare can complete without status, while a MORE_RESULTS boundary
    // supplies status before the command is known to have succeeded.
    pub(super) fn success(&mut self, i: usize, counts: &mut Counts) {
        for error in &mut self.errors[self.awaiting_success..] {
            error.next_success_index = Some(i);
            counts.errors_with_later_success += 1;
        }
        self.awaiting_success = self.errors.len();
    }

    pub(super) fn status(&mut self, status: Status) {
        for error in &mut self.errors[self.awaiting_status..] {
            error.next_status = Some(status);
        }
        self.awaiting_status = self.errors.len();
        self.last_observed_status = Some(status);
    }
}
