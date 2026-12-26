use super::progress::{FrameLimit, OpenState, Progress, SequenceContext, method};
use super::{
    InputError, MAP_CAPACITY, Report, Sockets, Source, bounded, decode, interim, named, nullable,
    stopped, values, withheld,
};
use crate::evidence::tcp::present;
use crate::http::timing::{Request, Samples};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Transaction {
    method: String,
    #[serde(deserialize_with = "values::<_, _, 8>")]
    interim_statuses: Vec<u16>,
    #[serde(deserialize_with = "nullable")]
    status: Option<u16>,
    #[serde(deserialize_with = "nullable")]
    reuse_idle_ns: Option<u64>,
    request_headers_ns: u64,
    request_body_ns: u64,
    #[serde(deserialize_with = "nullable")]
    final_ttfb_ns: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    response_headers_ns: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    response_body_ns: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Connection {
    #[serde(skip_serializing)]
    socket_cookie: String,
    #[serde(skip_serializing)]
    local_port: u16,
    outcome: String,
    #[serde(deserialize_with = "bounded::<_, _, 8>")]
    transactions: Vec<Transaction>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    first_transaction_index: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    repeated_request_segments: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pending_signal: Option<String>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    frame_limit: Option<FrameLimit>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    sequence_context: Option<SequenceContext>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    body_progress: Option<Progress>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    upload_progress: Option<Progress>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    open_state: Option<OpenState>,
}

impl Connection {
    fn valid_signal(&self, pending: usize) -> bool {
        let outcome = self.outcome.as_str();
        let upload = self.upload_progress.is_some();
        let open = self.open_state.as_ref();
        if let Some(state) = open
            && !state.valid(outcome, pending, self.body_progress.is_some(), upload)
        {
            return false;
        }
        let waiting = matches!(
            outcome,
            "awaiting_final" | "partial_response" | "awaiting_eof" | "reset_before_eof"
        ) || (outcome == "partial_request" && upload);
        match self.pending_signal.as_deref() {
            None => true,
            Some("early_error_headers" | "early_final_headers") => {
                outcome == "unmatched_response" && (pending > 0 || upload)
            }
            Some("open_at_stop") => waiting && outcome != "reset_before_eof",
            Some("server_reset" | "both_reset") => {
                waiting && open.is_none() && outcome != "awaiting_eof"
            }
            Some("server_fin") => {
                waiting && open.is_none() && !matches!(outcome, "awaiting_eof" | "reset_before_eof")
            }
            Some("client_reset" | "client_fin_only") => {
                waiting && open.is_none() && outcome != "reset_before_eof"
            }
            _ => false,
        }
    }

    fn valid_tail(&self, rolling: bool, pending: usize, responses: usize) -> bool {
        let outcome = self.outcome.as_str();
        let suppressed = withheld(outcome) || outcome == "missing_direction";
        let requests = self.transactions.len();
        let last = self.transactions.last();
        if self.first_transaction_index.is_some() != (rolling && !suppressed)
            || responses > 8
            || self
                .repeated_request_segments
                .is_some_and(|n| n == 0 || requests == 0)
            || self
                .frame_limit
                .as_ref()
                .is_some_and(|f| outcome != "limit_reached" || !f.valid(requests, responses))
            || self
                .sequence_context
                .as_ref()
                .is_some_and(|s| outcome != "sequence_discontinuity" || !s.observed())
            || !Progress::response(self.body_progress.as_ref(), outcome)
            || !self.valid_signal(pending)
        {
            return false;
        }
        if let Some(upload) = &self.upload_progress
            && (requests == 8
                || !upload.valid_upload()
                || !(outcome == "partial_request"
                    || stopped(outcome)
                    || matches!(outcome, "awaiting_eof" | "reset_before_eof")))
        {
            return false;
        }
        match outcome {
            "framed" => requests > 0 && pending == 0,
            "close_delimited" => {
                pending == 0
                    && last.is_some_and(|tx| {
                        tx.method != "HEAD" && !matches!(tx.status, Some(204 | 304))
                    })
            }
            "awaiting_final" => pending != 0,
            "partial_request" => requests < 8,
            "partial_response" => responses < 8,
            "awaiting_eof" | "reset_before_eof" => {
                pending != 0
                    && responses < 8
                    && self.transactions[requests - pending].method != "HEAD"
            }
            "no_request" => requests == 0,
            _ if suppressed => requests == 0,
            _ => stopped(outcome),
        }
    }
}

fn observe<'a>(
    samples: &mut Samples<'a>,
    report: &mut Report,
    row: &'a Connection,
    connection: usize,
    cookie: u64,
    rolling: bool,
) -> Option<()> {
    let offset = row.first_transaction_index.unwrap_or(0);
    let mut pending = 0;
    let mut responses = 0;
    for (index, tx) in row.transactions.iter().enumerate() {
        if !method(&tx.method)
            || !tx.interim_statuses.iter().copied().all(interim)
            || (pending > 0 && !tx.interim_statuses.is_empty())
            || ((pending > 0 || (index == 0 && offset == 0)) && tx.reuse_idle_ns.is_some())
        {
            return None;
        }
        for &code in &tx.interim_statuses {
            report.response(code);
            responses += 1;
        }
        match (
            tx.status,
            tx.final_ttfb_ns,
            tx.response_headers_ns,
            tx.response_body_ns,
        ) {
            (Some(status @ 200..=599), Some(wait), Some(headers), Some(body)) if pending == 0 => {
                if body != 0 && (tx.method == "HEAD" || matches!(status, 204 | 304)) {
                    return None;
                }
                let phases = [
                    tx.request_headers_ns,
                    tx.request_body_ns,
                    wait,
                    headers,
                    body,
                ];
                samples.completed.push(
                    Request::new(
                        cookie,
                        index,
                        &tx.method,
                        u64::from(status),
                        phases,
                        tx.reuse_idle_ns,
                    )?
                    .in_report(connection, offset),
                );
                report.response(status);
                responses += 1;
            }
            (None, None, None, None) => {
                tx.request_headers_ns.checked_add(tx.request_body_ns)?;
                pending += 1;
            }
            _ => return None,
        }
    }
    // An informational reply may precede the end of an upload. It uses
    // a response slot but cannot advance FIFO or start the final timer.
    if let Some(upload) = &row.upload_progress {
        samples.uploads += 1;
        let codes = upload.interim_statuses.as_ref()?;
        if pending != 0 && !codes.is_empty() {
            return None;
        }
        for &code in codes {
            report.response(code);
            responses += 1;
        }
    }
    samples.pending += pending;
    samples.sampled_connections += usize::from(row.transactions.len() > pending);
    row.valid_tail(rolling, pending, responses).then_some(())
}

pub(super) fn diagnose(text: &str, rolling: bool) -> Result<Report, InputError> {
    let (mut report, rows) = decode::<Connection>(text, Source::Timing)?;
    let mut sockets = Sockets::default();
    let mut samples = Samples::default();
    let mut paired = 0;
    for (i, row) in rows.iter().enumerate() {
        let cookie = sockets
            .register(&row.socket_cookie, row.local_port)
            .ok_or(InputError::InvalidConnection(i))?;
        observe(&mut samples, &mut report, row, i, cookie, rolling)
            .ok_or(InputError::InvalidConnection(i))?;
        paired += usize::from(row.outcome != "missing_direction");
        report.record(row, &row.outcome)?;
    }
    // A paired row uses one slot in each map. Each missing direction uses
    // one more slot somewhere, without evidence of which direction it was.
    if paired + rows.len() > 2 * MAP_CAPACITY {
        return Err(InputError::InconsistentCoverage);
    }
    let mut report = report.finish()?;
    report.timing_summary = Some(samples.summary(
        &report.observations,
        rolling,
        &json!(report.incomplete),
        &json!(report.counters),
    ));
    Ok(report)
}
