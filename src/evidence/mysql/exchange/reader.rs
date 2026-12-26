use super::*;
use crate::evidence::mysql::{Phase, Position};

struct Statement {
    prepare_index: usize,
    parameters: u16,
}

struct Reader<'a> {
    events: std::iter::Enumerate<std::vec::IntoIter<Tag>>,
    statements: BTreeMap<u32, Statement>,
    links: Links,
    exchange: Exchange,
    counts: &'a mut Counts,
    summary: &'a mut ExchangeSummary,
}

enum Stop {
    Invalid(usize),
    Pending(Awaiting),
}

type Read<T> = Result<T, Stop>;

pub(super) fn scan(
    trace: Trace,
    counts: &mut Counts,
    summary: &mut ExchangeSummary,
) -> Result<(Links, Exchange), usize> {
    let mut r = Reader {
        events: trace.events.into_iter().enumerate(),
        statements: BTreeMap::new(),
        links: Links::default(),
        exchange: Exchange {
            deprecate_eof: trace.deprecate_eof,
            commands: Vec::new(),
            unmatched_statement_indexes: Vec::new(),
        },
        counts,
        summary,
    };
    while let Some((i, tag)) = r.events.next() {
        let mut cmd = r.request(i, tag)?;
        match r.replies(&mut cmd) {
            Ok(()) => {}
            Err(Stop::Invalid(j)) => return Err(j),
            Err(Stop::Pending(stage)) => {
                cmd.awaiting = Some(stage);
                r.summary.open_commands += 1;
            }
        }
        r.summary.commands += 1;
        *r.summary.by_request.entry(cmd.request).or_default() += 1;
        if cmd.parts.len() >= 2 {
            r.summary.multi_part_commands += 1;
            r.summary.errors_after_more += usize::from(cmd.outcome == Outcome::Error);
            let completed_sets = cmd
                .parts
                .iter()
                .filter(|p| p.format.is_some() && p.status.is_some())
                .count();
            r.summary.multi_result_set_commands += usize::from(completed_sets >= 2);
        }
        r.exchange.commands.push(cmd);
    }
    r.summary.errors_with_next_status += r
        .links
        .errors
        .iter()
        .filter(|e| e.next_status.is_some())
        .count();
    Ok((r.links, r.exchange))
}

impl Reader<'_> {
    fn next(&mut self, stage: Awaiting) -> Read<(usize, Tag)> {
        self.events.next().ok_or(Stop::Pending(stage))
    }

    fn request(&mut self, i: usize, tag: Tag) -> Result<Command, usize> {
        let (request, id) = match tag {
            Tag::Query {} => (Request::Query, None),
            Tag::StmtPrepare {} => (Request::StmtPrepare, None),
            Tag::StmtExecute { statement_id } => (Request::StmtExecute, Some(statement_id)),
            Tag::StmtSendLongData {
                statement_id,
                parameter,
            } => {
                if self
                    .statements
                    .get(&statement_id)
                    .is_some_and(|s| parameter >= s.parameters)
                {
                    return Err(i);
                }
                (Request::StmtSendLongData, Some(statement_id))
            }
            Tag::StmtReset { statement_id } => (Request::StmtReset, Some(statement_id)),
            Tag::StmtClose { statement_id } => (Request::StmtClose, Some(statement_id)),
            _ => return Err(i),
        };
        let mut prepare_index = None;
        if let Some(id) = id {
            if let Some(s) = self.statements.get(&id) {
                prepare_index = Some(s.prepare_index);
                self.summary.linked_executes += usize::from(request == Request::StmtExecute);
            } else {
                // May be a mid-session trace, or the server may itself send
                // an unknown-statement error. Do not discard that reply.
                self.exchange.unmatched_statement_indexes.push(i);
                self.summary.unmatched_statement_requests += 1;
            }
            if request == Request::StmtClose {
                self.statements.remove(&id);
            }
        }
        Ok(Command {
            request_index: i,
            request,
            prepare_index,
            preparation: None,
            outcome: Outcome::Pending,
            end_index: None,
            awaiting: None,
            parts: Vec::new(),
        })
    }

    fn replies(&mut self, cmd: &mut Command) -> Read<()> {
        if matches!(cmd.request, Request::StmtClose | Request::StmtSendLongData) {
            cmd.outcome = Outcome::NoResponseExpected;
            return Ok(());
        }
        let mut stage = Awaiting::Reply;
        loop {
            let (i, tag) = self.next(stage)?;
            if let Tag::PrepareOk {
                statement_id,
                parameters,
                columns,
            } = tag
            {
                if cmd.request != Request::StmtPrepare
                    || self.statements.contains_key(&statement_id)
                {
                    return Err(Stop::Invalid(i));
                }
                cmd.preparation = Some(Preparation {
                    ok_index: i,
                    parameters,
                    columns,
                });
                let mut end = i;
                if parameters != 0 {
                    end = self.metadata(parameters, true)?;
                }
                if columns != 0 {
                    end = self.metadata(columns, false)?;
                }
                self.statements.insert(
                    statement_id,
                    Statement {
                        prepare_index: cmd.request_index,
                        parameters,
                    },
                );
                self.summary.completed_prepares += 1;
                self.complete(cmd, end);
                return Ok(());
            }
            let part = Part {
                start_index: i,
                format: None,
                columns: None,
                metadata_end_index: None,
                rows: 0,
                end_index: None,
                terminator: None,
                status: None,
            };
            let part_index = cmd.parts.len();
            cmd.parts.push(part);
            let part = cmd.parts.last_mut().ok_or(Stop::Invalid(i))?;
            let (end, terminator) = match tag {
                Tag::ResultStart { columns } if columns > 0 => {
                    let format = match cmd.request {
                        Request::Query => Format::Text,
                        Request::StmtExecute => Format::Binary,
                        _ => return Err(Stop::Invalid(i)),
                    };
                    part.format = Some(format);
                    part.columns = Some(columns);
                    let last = self.metadata(columns, false)?;
                    if !self.exchange.deprecate_eof {
                        part.metadata_end_index = Some(last);
                    }
                    self.rows(format, part)?
                }
                Tag::Error { .. } => (i, tag),
                Tag::Ok { .. } if cmd.request != Request::StmtPrepare => (i, tag),
                _ => return Err(Stop::Invalid(i)),
            };
            part.end_index = Some(end);
            let (kind, flags) = match terminator {
                Tag::Ok { status_flags } => (Terminator::Ok, status_flags),
                Tag::Eof { status_flags } => (Terminator::Eof, status_flags),
                Tag::Error {
                    errno,
                    sqlstate_bucket,
                } => {
                    let position = Position {
                        request_index: cmd.request_index,
                        part_index,
                    };
                    self.links
                        .error(
                            end,
                            Phase::Command,
                            Some(position),
                            errno,
                            &sqlstate_bucket,
                            self.counts,
                        )
                        .map_err(Stop::Invalid)?;
                    part.terminator = Some(Terminator::Error);
                    cmd.end_index = Some(end);
                    cmd.outcome = Outcome::Error;
                    return Ok(());
                }
                _ => return Err(Stop::Invalid(end)),
            };
            let status = self.status(end, flags)?;
            part.terminator = Some(kind);
            part.status = Some(status);
            if part.format.is_some() {
                self.counts.result_sets += 1;
            } else {
                self.counts.command_ok += 1;
            }
            if !status.more_results {
                self.complete(cmd, end);
                return Ok(());
            }
            if cmd.request == Request::StmtReset {
                return Err(Stop::Invalid(end));
            }
            stage = Awaiting::NextResult;
        }
    }

    fn complete(&mut self, cmd: &mut Command, i: usize) {
        cmd.end_index = Some(i);
        cmd.outcome = Outcome::Completed;
        self.links.success(i, self.counts);
    }

    fn metadata(&mut self, count: u16, params: bool) -> Read<usize> {
        let (definition, end) = if params {
            (Awaiting::ParameterDef, Awaiting::ParameterEnd)
        } else {
            (Awaiting::ColumnDef, Awaiting::MetadataEnd)
        };
        let mut last = 0;
        for _ in 0..count {
            let (i, tag) = self.next(definition)?;
            match (params, tag) {
                (true, Tag::ParameterDef {}) | (false, Tag::ColumnDef {}) => last = i,
                _ => return Err(Stop::Invalid(i)),
            }
        }
        if self.exchange.deprecate_eof {
            return Ok(last);
        }
        let (i, tag) = self.next(end)?;
        match tag {
            Tag::MetadataEnd {} => Ok(i),
            _ => Err(Stop::Invalid(i)),
        }
    }

    fn rows(&mut self, format: Format, part: &mut Part) -> Read<(usize, Tag)> {
        loop {
            let (i, tag) = self.next(Awaiting::RowOrEnd)?;
            match tag {
                Tag::TextRow {} if format == Format::Text => {}
                Tag::BinaryRow {} if format == Format::Binary => {}
                Tag::Error { .. } => return Ok((i, tag)),
                Tag::Ok { .. } if self.exchange.deprecate_eof => return Ok((i, tag)),
                Tag::Eof { .. } if !self.exchange.deprecate_eof => return Ok((i, tag)),
                _ => return Err(Stop::Invalid(i)),
            }
            part.rows += 1;
            self.counts.rows += 1;
        }
    }

    fn status(&mut self, i: usize, flags: u16) -> Read<Status> {
        // Cursor fetches and OUT parameters have different end semantics.
        if flags & (0x40 | 0x80 | 0x1000) != 0 {
            return Err(Stop::Invalid(i));
        }
        let status = Status {
            event_index: i,
            in_trans: flags & 1 != 0,
            autocommit: flags & 2 != 0,
            more_results: flags & 8 != 0,
        };
        self.summary.status_samples += 1;
        self.summary.in_trans_samples += usize::from(status.in_trans);
        self.summary.autocommit_samples += usize::from(status.autocommit);
        if let Some(prev) = self.links.last_observed_status {
            self.summary.entered_transaction += usize::from(!prev.in_trans && status.in_trans);
            self.summary.left_transaction += usize::from(prev.in_trans && !status.in_trans);
            self.summary.autocommit_changes += usize::from(prev.autocommit != status.autocommit);
        }
        self.links.status(status);
        Ok(status)
    }
}
