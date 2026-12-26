use super::input::Markers;
use super::{InputError, MessageHeader, MessageTotals, Messages};
use crate::evidence::http2::{self, Frame, Side, State};
use serde::Serialize;
use std::collections::BTreeMap;

pub fn status_name(code: u8) -> Option<&'static str> {
    const NAMES: [&str; 17] = [
        "OK",
        "CANCELLED",
        "UNKNOWN",
        "INVALID_ARGUMENT",
        "DEADLINE_EXCEEDED",
        "NOT_FOUND",
        "ALREADY_EXISTS",
        "PERMISSION_DENIED",
        "RESOURCE_EXHAUSTED",
        "FAILED_PRECONDITION",
        "ABORTED",
        "OUT_OF_RANGE",
        "UNIMPLEMENTED",
        "INTERNAL",
        "UNAVAILABLE",
        "DATA_LOSS",
        "UNAUTHENTICATED",
    ];
    NAMES.get(usize::from(code)).copied()
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    StatusOk,
    StatusError,
    ResetWithoutStatus,
    MissingStatus,
    Pending,
    Ambiguous,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusSource {
    Trailers,
    TrailersOnly,
}

#[derive(Debug, Serialize)]
pub struct Reset {
    pub from: Side,
    pub event_index: usize,
    pub error_code: u32,
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub connection_index: usize,
    pub stream_id: u32,
    pub request_headers_at: usize,
    pub http_status: Option<u16>,
    pub grpc_status: Option<u8>,
    pub grpc_status_name: Option<&'static str>,
    pub status_at: Option<usize>,
    pub status_source: Option<StatusSource>,
    pub outcome: Outcome,
    pub client: Messages,
    pub server: Messages,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset: Option<Reset>,
}

#[derive(Debug, Serialize)]
pub struct Unlinked {
    pub connection_index: usize,
    pub event_index: usize,
    pub stream_id: u32,
    pub from: Side,
    pub issue: http2::Issue,
    pub grpc_status: Option<u8>,
    pub message_headers: Vec<MessageHeader>,
}

#[derive(Debug, Default, Serialize)]
pub struct ExchangeSummary {
    pub requests: Vec<Request>,
    pub by_grpc_status: BTreeMap<u8, usize>,
    pub status_ok: usize,
    pub status_error: usize,
    pub http_200_rpc_errors: usize,
    pub http_200_rpc_error_indexes: Vec<usize>,
    pub trailers_only: usize,
    pub reset_without_status: usize,
    pub missing_status: usize,
    pub pending: usize,
    pub ambiguous: usize,
    pub repeated_client: usize,
    pub repeated_server: usize,
    pub repeated_both: usize,
    pub client: MessageTotals,
    pub server: MessageTotals,
    pub unlinked: Vec<Unlinked>,
}

impl Request {
    fn new(request: &http2::Request) -> Self {
        Self {
            connection_index: request.connection_index,
            stream_id: request.stream_id,
            request_headers_at: request.request_headers_at,
            http_status: request.status,
            grpc_status: None,
            grpc_status_name: None,
            status_at: None,
            status_source: None,
            outcome: Outcome::Pending,
            client: Messages::default(),
            server: Messages::default(),
            reset: None,
        }
    }

    fn observe(&mut self, at: usize, event: &http2::Event, markers: Markers) -> bool {
        if let Some(code) = markers.grpc_status {
            self.grpc_status = Some(code);
            self.grpc_status_name = status_name(code);
            self.status_at = Some(at);
            self.status_source = Some(if matches!(event.frame, Frame::ResponseHeaders { .. }) {
                StatusSource::TrailersOnly
            } else {
                StatusSource::Trailers
            });
        }
        match event.frame {
            Frame::RstStream { error_code, .. } => {
                self.reset = Some(Reset {
                    from: event.from,
                    event_index: at,
                    error_code,
                });
            }
            Frame::Data { data_octets, .. } => {
                let side = match event.from {
                    Side::Client => &mut self.client,
                    Side::Server => &mut self.server,
                };
                return side.consume(at, data_octets, markers.message_headers);
            }
            _ => {}
        }
        true
    }

    fn outcome(&self, transport: &http2::Request) -> Outcome {
        // Never manufacture a grpc-status from HTTP or RST_STREAM. An early
        // terminal response remains visible even after the server stops upload.
        if transport.state == State::Ambiguous {
            Outcome::Ambiguous
        } else if let Some(code) = self.grpc_status {
            if code == 0 {
                Outcome::StatusOk
            } else {
                Outcome::StatusError
            }
        } else if transport.response_end_at.is_some() {
            Outcome::MissingStatus
        } else if self.reset.is_some() {
            Outcome::ResetWithoutStatus
        } else {
            Outcome::Pending
        }
    }
}

impl ExchangeSummary {
    fn finish(&mut self, requests: &[http2::Request], gaps: &mut Vec<usize>) {
        for (index, (rpc, stream)) in self.requests.iter_mut().zip(requests).enumerate() {
            rpc.outcome = rpc.outcome(stream);
            match rpc.outcome {
                Outcome::StatusOk => self.status_ok += 1,
                Outcome::StatusError => {
                    self.status_error += 1;
                    if rpc.http_status == Some(200) {
                        self.http_200_rpc_error_indexes.push(index);
                    }
                }
                Outcome::ResetWithoutStatus => self.reset_without_status += 1,
                Outcome::MissingStatus => self.missing_status += 1,
                Outcome::Pending => self.pending += 1,
                Outcome::Ambiguous => self.ambiguous += 1,
            }
            if rpc.outcome != Outcome::Ambiguous
                && let Some(code) = rpc.grpc_status
            {
                *self.by_grpc_status.entry(code).or_default() += 1;
                self.trailers_only +=
                    usize::from(rpc.status_source == Some(StatusSource::TrailersOnly));
            }
            let client = rpc.client.messages.len() > 1;
            let server = rpc.server.messages.len() > 1;
            self.repeated_client += usize::from(client);
            self.repeated_server += usize::from(server);
            self.repeated_both += usize::from(client && server);
            self.client.add(&rpc.client);
            self.server.add(&rpc.server);
            if rpc.client.partial.is_some()
                || rpc.server.partial.is_some()
                || matches!(
                    rpc.outcome,
                    Outcome::MissingStatus | Outcome::Pending | Outcome::Ambiguous
                )
            {
                gaps.push(rpc.connection_index);
            }
        }
        self.http_200_rpc_errors = self.http_200_rpc_error_indexes.len();
    }
}

pub(super) fn read(
    transport: &http2::Report,
    markers: Vec<Vec<Markers>>,
    gaps: &mut Vec<usize>,
) -> Result<ExchangeSummary, InputError> {
    let requests = &transport
        .exchange_summary
        .as_ref()
        .ok_or(InputError::InvalidReport)?
        .requests;
    let mut summary = ExchangeSummary {
        requests: requests.iter().map(Request::new).collect(),
        ..Default::default()
    };
    if transport.observations.len() != markers.len() {
        return Err(InputError::InvalidReport);
    }
    for (i, (row, annotations)) in transport.observations.iter().zip(markers).enumerate() {
        let events = row
            .events
            .as_ref()
            .filter(|events| events.len() == annotations.len())
            .ok_or(InputError::InvalidConnection(i))?;
        for (j, (event, markers)) in events.iter().zip(annotations).enumerate() {
            let invalid = || InputError::InvalidEvent(i, j);
            if let Some(index) = event.request_index {
                let rpc = summary.requests.get_mut(index).ok_or_else(invalid)?;
                if rpc.connection_index != i
                    || Some(rpc.stream_id) != event.frame.stream_id()
                    || !rpc.observe(j, event, markers)
                {
                    return Err(invalid());
                }
            } else if markers.grpc_status.is_some() || !markers.message_headers.is_empty() {
                // Keep late and orphan evidence separate, even when a later
                // request on another connection has the very same stream ID.
                summary.unlinked.push(Unlinked {
                    connection_index: i,
                    event_index: j,
                    stream_id: event.frame.stream_id().ok_or_else(invalid)?,
                    from: event.from,
                    issue: event.issue.ok_or_else(invalid)?,
                    grpc_status: markers.grpc_status,
                    message_headers: markers.message_headers,
                });
            }
        }
    }
    summary.finish(requests, gaps);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::{
        framed,
        grpc::{TRACE, input},
    };

    #[test]
    fn mismatched_projection_lengths_and_foreign_request_indexes_are_not_silently_zipped() {
        let raw = include_str!("../../../docs/fixtures/grpc-evidence-resets-synthetic.json");
        let project = || input::project(framed::trace_rows(raw, TRACE).unwrap()).unwrap();
        let (transport, mut annotations) = project();
        annotations.pop();
        assert_eq!(
            read(&transport, annotations, &mut vec![]).unwrap_err(),
            InputError::InvalidReport
        );
        let (transport, mut annotations) = project();
        annotations[0].pop();
        assert_eq!(
            read(&transport, annotations, &mut vec![]).unwrap_err(),
            InputError::InvalidConnection(0)
        );
        // Other stream, same stream ID in the next connection, unknown index.
        for foreign in [1, 3, usize::MAX] {
            let (mut transport, annotations) = project();
            transport.observations[0].events.as_mut().unwrap()[1].request_index = Some(foreign);
            assert_eq!(
                read(&transport, annotations, &mut vec![]).unwrap_err(),
                InputError::InvalidEvent(0, 1)
            );
        }
    }
}
