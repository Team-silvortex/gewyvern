use super::super::framed::MAX_EVENTS;
use super::{InputError, Position};
use crate::evidence::{Assessment, grpc, http, http2};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Transport {
    Http(Box<http::Report>),
    Http2(Box<http2::Report>),
    Grpc(Box<grpc::Report>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Success,
    HttpError,
    GrpcError,
    UnexpectedStatus,
    MissingGrpcStatus,
    Reset,
    Pending,
    Ambiguous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    NotRetained,
    NotPost,
    NoRequest,
    WrongStream,
    WrongEvent,
    AfterReset,
    AfterEnd,
    SignalMismatch,
    UnexpectedResponse,
    MissingResponse,
    IncompleteMessage,
    NotUnary,
    IncompleteUpload,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Link {
    pub request_at: Position,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_index: Option<usize>,
    pub http_status: Option<u16>,
    pub http_response_complete: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grpc_status: Option<u8>,
    pub delivery: Delivery,
}

pub(super) struct Resolved {
    pub link: Link,
    pub issue: Option<Issue>,
    pub empty_request: bool,
    pub empty_response: bool,
}

#[derive(Default, Clone, Copy)]
struct HasPayload {
    client: bool,
    server: bool,
}

pub(super) struct Links<'a> {
    source: &'a Transport,
    bodies: Vec<HasPayload>,
}

impl Delivery {
    fn http(status: Option<u16>) -> Self {
        match status {
            Some(200) => Self::Success,
            Some(400..=599) => Self::HttpError,
            Some(_) => Self::UnexpectedStatus,
            None => Self::Pending,
        }
    }

    fn stream(stream: &http2::Request, rpc: Option<&grpc::Request>) -> Self {
        if stream.state == http2::State::Ambiguous {
            return Self::Ambiguous;
        }
        if stream.response_end_at.is_none() {
            return if stream.reset_at.is_some() {
                Self::Reset
            } else {
                Self::Pending
            };
        }
        let Some(rpc) = rpc else {
            return Self::http(stream.status);
        };
        match rpc.grpc_status {
            Some(1..) => Self::GrpcError,
            Some(0) if stream.status == Some(200) => Self::Success,
            Some(0) => Self::UnexpectedStatus,
            None if matches!(stream.status, Some(400..=599)) => Self::HttpError,
            None => Self::MissingGrpcStatus,
        }
    }
}

impl Transport {
    pub(super) fn read(text: &str, kind: &str) -> Result<Self, InputError> {
        match kind {
            "http11_first_response_status"
            | "http11_response_sequence"
            | "http11_request_timing" => http::diagnose(text)
                .map(|r| Self::Http(Box::new(r)))
                .map_err(InputError::Http),
            grpc::TRACE => grpc::read_source(text, kind)
                .map(|r| Self::Grpc(Box::new(r)))
                .map_err(InputError::Framed),
            _ => http2::read_source(text, kind)
                .map(|r| Self::Http2(Box::new(r)))
                .map_err(InputError::Framed),
        }
    }

    pub(super) fn coverage(&self) -> (usize, &[usize], &Assessment) {
        match self {
            Self::Http(r) => (r.connections, &r.gap_connection_indexes, &r.assessment),
            Self::Http2(r) => (r.connections, &r.gap_connection_indexes, &r.assessment),
            Self::Grpc(r) => (r.connections, &r.gap_connection_indexes, &r.assessment),
        }
    }

    pub(super) fn accepts_markers(&self) -> bool {
        match self {
            Self::Http(r) => r.source_kind == http::Source::Timing,
            Self::Http2(r) => r.exchange_summary.is_some(),
            Self::Grpc(r) => r.exchange_summary.is_some(),
        }
    }

    pub(super) fn valid_position(&self, at: Position) -> bool {
        at.connection() < self.coverage().0
            && match at {
                Position::Transaction { .. } => matches!(self, Self::Http(_)),
                Position::Stream {
                    stream_id,
                    event_index,
                    ..
                } => {
                    !matches!(self, Self::Http(_))
                        && stream_id % 2 == 1
                        && stream_id <= 0x7fff_ffff
                        && event_index < MAX_EVENTS
                }
            }
    }

    // The socket's byte totals also include unlinked DATA. Count only linked
    // body bytes here: padding or a late fragment cannot justify a receipt.
    pub(super) fn links(&self) -> Links<'_> {
        let mut bodies = Vec::new();
        if let Self::Http2(h) = self
            && let Some(s) = &h.exchange_summary
        {
            bodies.resize(s.requests.len(), HasPayload::default());
            for event in h
                .observations
                .iter()
                .flat_map(|r| r.events.iter().flatten())
            {
                if let http2::Frame::Data {
                    data_octets: 1.., ..
                } = event.frame
                    && let Some(body) = event.request_index.and_then(|i| bodies.get_mut(i))
                {
                    match event.from {
                        http2::Side::Client => body.client = true,
                        http2::Side::Server => body.server = true,
                    }
                }
            }
        }
        Links {
            source: self,
            bodies,
        }
    }
}

impl Links<'_> {
    // A response must point back through the transport's own pairing. No
    // matching by marker order, signal, status, or a stream ID by itself.
    pub(super) fn resolve(&self, at: Position, reply: bool) -> Result<Resolved, Issue> {
        let i = at.connection();
        if let Transport::Http(report) = self.source {
            let Position::Transaction {
                socket_transaction_index,
                ..
            } = at
            else {
                return Err(Issue::WrongEvent);
            };
            let (index, method, status) = report
                .retained_transaction(i, socket_transaction_index)
                .ok_or(Issue::NotRetained)?;
            if method != "POST" {
                return Err(Issue::NotPost);
            }
            return Ok(Resolved {
                link: Link {
                    request_at: at,
                    transaction_index: Some(index),
                    request_index: None,
                    http_status: status,
                    http_response_complete: status.is_some(),
                    grpc_status: None,
                    delivery: Delivery::http(status),
                },
                issue: None,
                empty_request: false,
                empty_response: false,
            });
        }
        let Position::Stream {
            stream_id,
            event_index,
            ..
        } = at
        else {
            return Err(Issue::WrongEvent);
        };
        let (h2, grpc) = match self.source {
            Transport::Grpc(g) => (&g.transport, g.exchange_summary.as_ref()),
            Transport::Http2(h) => (h.as_ref(), None),
            Transport::Http(_) => return Err(Issue::WrongEvent),
        };
        let event = h2
            .observations
            .get(i)
            .and_then(|r| r.events.as_ref())
            .and_then(|e| e.get(event_index))
            .ok_or(Issue::WrongEvent)?;
        if event.frame.stream_id() != Some(stream_id) {
            return Err(Issue::WrongStream);
        }
        let index = event.request_index.ok_or(match event.issue {
            Some(http2::Issue::AfterReset) => Issue::AfterReset,
            Some(http2::Issue::AfterEnd) => Issue::AfterEnd,
            _ => Issue::NoRequest,
        })?;
        let stream = h2
            .exchange_summary
            .as_ref()
            .and_then(|s| s.requests.get(index))
            .ok_or(Issue::NoRequest)?;
        let rpc = grpc
            .map(|s| s.requests.get(index).ok_or(Issue::NoRequest))
            .transpose()?;
        let expected = match (reply, rpc) {
            (false, _) => Some(stream.request_headers_at),
            (true, None) => stream.response_end_at,
            (true, Some(r)) => match r.server.messages.as_slice() {
                [message] => Some(message.completed_at),
                _ => return Err(Issue::NotUnary),
            },
        };
        if expected != Some(event_index) {
            return Err(Issue::WrongEvent);
        }
        let delivery = Delivery::stream(stream, rpc);
        // Check the upload when the receipt was observed, not at EOF. A
        // gRPC status can arrive later than the Export response message.
        let receipt_at = rpc
            .and_then(|r| r.server.messages.first().map(|m| m.completed_at))
            .or(stream.response_end_at);
        let issue = if let Some(r) = rpc
            && (r.client.partial.is_some() || r.server.partial.is_some())
        {
            Some(Issue::IncompleteMessage)
        } else if let Some(r) = rpc
            && (r.client.messages.len() > 1
                || r.server.messages.len() > 1
                || delivery == Delivery::Success
                    && (r.client.messages.len() != 1 || r.server.messages.len() != 1))
        {
            Some(Issue::NotUnary)
        } else if delivery == Delivery::Success
            && !matches!((stream.request_end_at, receipt_at), (Some(end), Some(at)) if end < at)
        {
            Some(Issue::IncompleteUpload)
        } else {
            None
        };
        let (empty_request, empty_response) = if let Some(r) = rpc {
            (empty_message(&r.client), empty_message(&r.server))
        } else {
            let body = self.bodies.get(index).ok_or(Issue::NoRequest)?;
            (
                stream.request_end_at.is_some() && !body.client,
                stream.response_end_at.is_some() && !body.server,
            )
        };
        Ok(Resolved {
            link: Link {
                request_at: Position::Stream {
                    connection_index: i,
                    stream_id,
                    event_index: stream.request_headers_at,
                },
                transaction_index: None,
                request_index: Some(index),
                http_status: stream.status,
                http_response_complete: stream.response_end_at.is_some(),
                grpc_status: rpc.and_then(|r| r.grpc_status),
                delivery,
            },
            issue,
            empty_request,
            empty_response,
        })
    }
}

fn empty_message(side: &grpc::Messages) -> bool {
    matches!(side.messages.as_slice(), [m] if !m.compressed && m.message_octets == 0)
}
