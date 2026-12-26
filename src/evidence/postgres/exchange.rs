//! A connection-local FIFO of response groups. Frontend work can be queued
//! ahead of an earlier ReadyForQuery, so send-time state is not start state.
use super::model::{Event, Kind, Ready};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Simple,
    Extended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    AwaitingResponse,
    AwaitingSync,
    AwaitingReady,
    ErrorAwaitingSync,
    ErrorAwaitingReady,
    ErrorReady,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Pending,
    Completed,
    Suspended,
    Error,
    UnansweredAfterError,
    InferredSkipped,
}

#[derive(Debug, Serialize)]
pub struct Operation {
    pub request_index: usize,
    pub request: Kind,
    pub disposition: Disposition,
    pub terminal_index: Option<usize>,
    pub data_rows: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameter_description_index: Option<usize>,
}

impl Operation {
    fn new(index: usize, request: Kind) -> Self {
        Self {
            request_index: index,
            request,
            disposition: Disposition::Pending,
            terminal_index: None,
            data_rows: 0,
            parameter_description_index: None,
        }
    }

    fn finish(&mut self, index: usize, disposition: Disposition) {
        self.disposition = disposition;
        self.terminal_index = Some(index);
    }

    fn response(&mut self, index: usize, kind: Kind) -> Result<bool, usize> {
        use Kind::*;
        let disposition = match (self.request, kind) {
            (Parse, ParseComplete)
            | (Bind, BindComplete)
            | (Close, CloseComplete)
            | (DescribePortal, RowDescription | NoData)
            | (Execute, CommandComplete) => Disposition::Completed,
            (Execute, EmptyQueryResponse) if self.data_rows == 0 => Disposition::Completed,
            (DescribeStatement, ParameterDescription)
                if self.parameter_description_index.is_none() =>
            {
                self.parameter_description_index = Some(index);
                return Ok(false);
            }
            (DescribeStatement, RowDescription | NoData)
                if self.parameter_description_index.is_some() =>
            {
                Disposition::Completed
            }
            (Execute, DataRow) => {
                self.data_rows += 1;
                return Ok(false);
            }
            (Execute, PortalSuspended) => Disposition::Suspended,
            _ => return Err(index),
        };
        self.finish(index, disposition);
        Ok(true)
    }
}

#[derive(Debug, Serialize)]
pub struct Cycle {
    pub mode: Mode,
    pub status: Status,
    pub previous_ready: Option<Ready>,
    pub sync_index: Option<usize>,
    pub ready: Option<Ready>,
    pub error_index: Option<usize>,
    pub error_stage: Option<Kind>,
    pub operations: Vec<Operation>,
    #[serde(skip)]
    next: usize,
    #[serde(skip)]
    simple_last: Option<Kind>,
}

impl Cycle {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            status: Status::AwaitingResponse,
            previous_ready: None,
            sync_index: None,
            ready: None,
            error_index: None,
            error_stage: None,
            operations: Vec::new(),
            next: 0,
            simple_last: None,
        }
    }

    fn needs_sync(&self) -> bool {
        self.mode == Mode::Extended && self.sync_index.is_none()
    }

    fn error(&mut self, index: usize) -> Result<(), usize> {
        if let Some(op) = self.operations.get_mut(self.next) {
            self.error_stage = Some(op.request);
            op.finish(index, Disposition::Error);
            self.next += 1;
        } else if self.sync_index.is_some() {
            // Sync itself can report an error. Do not discard the next group.
            self.error_stage = Some(Kind::Sync);
        } else {
            return Err(index);
        }
        self.error_index = Some(index);
        Ok(())
    }

    // A simple Query can have multiple statement completions and a single
    // ReadyForQuery. There is no Sync and we do not identify statements.
    fn simple(&mut self, index: usize, kind: Kind) -> Result<(), usize> {
        use Kind::*;
        if self.simple_last == Some(EmptyQueryResponse) {
            return Err(index);
        }
        let in_rows = matches!(self.simple_last, Some(RowDescription | DataRow));
        match kind {
            DataRow if in_rows => self.operations[0].data_rows += 1,
            RowDescription if !in_rows => {}
            EmptyQueryResponse if self.simple_last.is_none() => {}
            CommandComplete => {}
            _ => return Err(index),
        }
        self.simple_last = Some(kind);
        Ok(())
    }

    fn simple_terminal(&self) -> bool {
        matches!(
            self.simple_last,
            Some(Kind::CommandComplete | Kind::EmptyQueryResponse)
        )
    }

    fn consume(&mut self, index: usize, event: &Event) -> Result<(), usize> {
        if event.kind == Kind::Ready {
            if self.needs_sync() {
                return Err(index);
            }
            if self.error_index.is_none() {
                if self.mode == Mode::Simple {
                    if !self.simple_terminal() {
                        return Err(index);
                    }
                    self.operations[0].finish(index, Disposition::Completed);
                    self.next += 1;
                } else if self.next != self.operations.len() {
                    return Err(index);
                }
            }
            self.ready = Some(Ready {
                event_index: index,
                state: event.state.ok_or(index)?,
            });
        } else if self.error_index.is_some() {
            return Err(index);
        } else if event.kind == Kind::ErrorResponse {
            self.error(index)?;
        } else if self.mode == Mode::Simple {
            self.simple(index, event.kind)?;
        } else if self
            .operations
            .get_mut(self.next)
            .ok_or(index)?
            .response(index, event.kind)?
        {
            self.next += 1;
        }
        Ok(())
    }

    fn summarize(&mut self, summary: &mut ExchangeSummary) {
        let failed = self.error_index.is_some();
        self.status = match (failed, self.ready.is_some(), self.needs_sync()) {
            (true, true, _) => Status::ErrorReady,
            (true, false, true) => Status::ErrorAwaitingSync,
            (true, false, false) => Status::ErrorAwaitingReady,
            (false, true, _) => Status::Ready,
            (false, false, _) if self.next < self.operations.len() && !self.simple_terminal() => {
                Status::AwaitingResponse
            }
            (false, false, true) => Status::AwaitingSync,
            (false, false, false) => Status::AwaitingReady,
        };
        summary.cycles += 1;
        summary.open_cycles += usize::from(self.ready.is_none());
        if self.sync_index.is_some() {
            summary.syncs += 1;
            summary.syncs_with_ready += usize::from(self.ready.is_some());
        }
        if failed && self.mode == Mode::Extended {
            if self.ready.is_some() {
                summary.errors_with_sync_and_ready += 1;
            } else if self.needs_sync() {
                summary.errors_without_sync += 1;
            } else {
                summary.errors_awaiting_ready += 1;
            }
            for op in &mut self.operations[self.next..] {
                op.disposition = if self.ready.is_some() {
                    summary.inferred_skipped += 1;
                    Disposition::InferredSkipped
                } else {
                    Disposition::UnansweredAfterError
                };
            }
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct ExchangeSummary {
    pub cycles: usize,
    pub open_cycles: usize,
    pub syncs: usize,
    pub syncs_with_ready: usize,
    pub errors_with_sync_and_ready: usize,
    pub errors_without_sync: usize,
    pub errors_awaiting_ready: usize,
    pub inferred_skipped: usize,
    pub portal_suspensions: usize,
}

pub(super) fn correlate(
    events: &[Event],
    summary: &mut ExchangeSummary,
) -> Result<Vec<Cycle>, usize> {
    use Kind::*;
    let mut cycles: Vec<Cycle> = Vec::new();
    let mut current = 0;
    let mut previous = None;
    for (i, event) in events.iter().enumerate() {
        if i == 0 {
            if event.kind != Ready {
                return Err(i);
            }
            previous = Some(super::model::Ready {
                event_index: i,
                state: event.state.ok_or(i)?,
            });
            continue;
        }
        let open = cycles.last().is_some_and(Cycle::needs_sync);
        match event.kind {
            Flush | NotificationResponse | NoticeResponse | ParameterStatus => {}
            Query => {
                if open {
                    return Err(i);
                }
                let mut cycle = Cycle::new(Mode::Simple);
                cycle.operations.push(Operation::new(i, Query));
                cycles.push(cycle);
            }
            Parse | Bind | Execute | Close | DescribeStatement | DescribePortal | Sync => {
                if !open {
                    cycles.push(Cycle::new(Mode::Extended));
                }
                let cycle = cycles.last_mut().ok_or(i)?;
                if event.kind == Sync {
                    cycle.sync_index = Some(i);
                } else {
                    cycle.operations.push(Operation::new(i, event.kind));
                }
            }
            _ => {
                let cycle = cycles.get_mut(current).ok_or(i)?;
                cycle.consume(i, event)?;
                summary.portal_suspensions += usize::from(event.kind == PortalSuspended);
                current += usize::from(cycle.ready.is_some());
            }
        }
    }
    for cycle in &mut cycles {
        cycle.previous_ready = previous;
        previous = cycle.ready;
        cycle.summarize(summary);
    }
    Ok(cycles)
}
