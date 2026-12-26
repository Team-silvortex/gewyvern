//! A client-side, ordered trace of a non-cursor command stream. Only
//! positions, counts and decoded status bits leave the correlator.
mod reader;

use super::super::framed::MAX_EVENTS;
use super::{Counts, Links, Status};
use crate::export::observations::bounded;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    deprecate_eof: bool,
    #[serde(deserialize_with = "bounded::<_, _, MAX_EVENTS>")]
    events: Vec<Tag>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Tag {
    Query {},
    StmtPrepare {},
    StmtExecute {
        statement_id: u32,
    },
    StmtSendLongData {
        statement_id: u32,
        parameter: u16,
    },
    StmtReset {
        statement_id: u32,
    },
    StmtClose {
        statement_id: u32,
    },
    PrepareOk {
        statement_id: u32,
        parameters: u16,
        columns: u16,
    },
    ParameterDef {},
    ColumnDef {},
    MetadataEnd {},
    ResultStart {
        columns: u16,
    },
    TextRow {},
    BinaryRow {},
    Ok {
        status_flags: u16,
    },
    Eof {
        status_flags: u16,
    },
    Error {
        errno: u16,
        sqlstate_bucket: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Query,
    StmtPrepare,
    StmtExecute,
    StmtSendLongData,
    StmtReset,
    StmtClose,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    Error,
    NoResponseExpected,
    Pending,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Awaiting {
    Reply,
    ParameterDef,
    ParameterEnd,
    ColumnDef,
    MetadataEnd,
    RowOrEnd,
    NextResult,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Text,
    Binary,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Terminator {
    Ok,
    Eof,
    Error,
}

#[derive(Debug, Serialize)]
pub struct Part {
    pub start_index: usize,
    pub format: Option<Format>,
    pub columns: Option<u16>,
    pub metadata_end_index: Option<usize>,
    pub rows: usize,
    pub end_index: Option<usize>,
    pub terminator: Option<Terminator>,
    pub status: Option<Status>,
}

#[derive(Debug, Serialize)]
pub struct Preparation {
    pub ok_index: usize,
    pub parameters: u16,
    pub columns: u16,
}

#[derive(Debug, Serialize)]
pub struct Command {
    pub request_index: usize,
    pub request: Request,
    pub prepare_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preparation: Option<Preparation>,
    pub outcome: Outcome,
    pub end_index: Option<usize>,
    pub awaiting: Option<Awaiting>,
    pub parts: Vec<Part>,
}

#[derive(Debug, Default, Serialize)]
pub struct ExchangeSummary {
    pub commands: usize,
    pub by_request: BTreeMap<Request, usize>,
    pub completed_prepares: usize,
    pub linked_executes: usize,
    pub unmatched_statement_requests: usize,
    pub open_commands: usize,
    pub multi_part_commands: usize,
    pub multi_result_set_commands: usize,
    pub errors_after_more: usize,
    pub status_samples: usize,
    pub in_trans_samples: usize,
    pub autocommit_samples: usize,
    pub entered_transaction: usize,
    pub left_transaction: usize,
    pub autocommit_changes: usize,
    pub errors_with_next_status: usize,
}

#[derive(Debug, Serialize)]
pub struct Exchange {
    pub deprecate_eof: bool,
    pub commands: Vec<Command>,
    pub unmatched_statement_indexes: Vec<usize>,
}

impl Trace {
    pub(super) fn scan(
        self,
        counts: &mut Counts,
        summary: &mut ExchangeSummary,
    ) -> Result<(Links, Exchange), usize> {
        counts.events += self.events.len();
        reader::scan(self, counts, summary)
    }
}
