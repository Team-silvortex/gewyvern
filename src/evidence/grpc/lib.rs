//! Evaluate RPC markers independently of HTTP/2 frame decoding.
mod messages;
mod policy;

use gewyvern_evidence::{
    framed::InputError,
    stream::{Issue, Side},
};
pub use messages::{Message, MessageHeader, MessageTotals, Messages, Partial};
pub use policy::{ExchangeSummary, Outcome};
use policy::{Record, Stage, compiled};
use serde::Serialize;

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
    pub issue: Issue,
    pub grpc_status: Option<u8>,
    pub message_headers: Vec<MessageHeader>,
}

#[doc(hidden)]
pub struct StreamEnd {
    pub ambiguous: bool,
    pub response_ended: bool,
}

impl ExchangeSummary {
    #[doc(hidden)]
    pub fn finish(
        &mut self,
        streams: impl ExactSizeIterator<Item = StreamEnd>,
        gaps: &mut Vec<usize>,
    ) -> Result<(), InputError> {
        if streams.len() != self.requests.len() {
            return Err(InputError::InvalidReport);
        }
        let p = compiled();
        for (index, stream) in streams.enumerate() {
            let rpc = self
                .requests
                .get_mut(index)
                .ok_or(InputError::InvalidReport)?;
            p.finish(
                rpc.grpc_status,
                stream.ambiguous,
                stream.response_ended,
                rpc.reset.is_some(),
            )
            .project(&mut rpc.outcome);
            let action = p.summary(rpc.outcome, rpc.http_status.map(u64::from));
            if action.record == Some(Record::Http200Error) {
                self.http_200_rpc_error_indexes.push(index);
            }
            if action.record.is_some()
                && let Some(code) = rpc.grpc_status
            {
                *self.by_grpc_status.entry(code).or_default() += 1;
                self.trailers_only +=
                    usize::from(rpc.status_source == Some(StatusSource::TrailersOnly));
            }
            let client = rpc.client.messages.len();
            let server = rpc.server.messages.len();
            self.client.add(&rpc.client);
            self.server.add(&rpc.server);
            if rpc.client.partial.is_some() || rpc.server.partial.is_some() || action.mark.is_some()
            {
                gaps.push(rpc.connection_index);
            }
            self.apply(action);
            self.apply(p.messages(Stage::Client, client, client));
            self.apply(p.messages(Stage::Server, server, client));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_summary_keeps_stream_ownership_and_fragmented_messages() {
        let mut summary = ExchangeSummary::default();
        for connection_index in 0..2 {
            let mut client = Messages::default();
            assert!(client.consume(1, 2, vec![]));
            assert!(client.consume(
                2,
                4,
                vec![MessageHeader {
                    compressed: false,
                    message_octets: 1
                }]
            ));
            summary.requests.push(Request {
                connection_index,
                stream_id: 1,
                request_headers_at: 0,
                http_status: Some(200),
                grpc_status: Some(14),
                grpc_status_name: status_name(14),
                status_at: Some(3),
                status_source: Some(StatusSource::TrailersOnly),
                outcome: Outcome::Pending,
                client,
                server: Messages::default(),
                reset: None,
            });
        }
        let mut gaps = vec![];
        assert_eq!(
            summary.finish(std::iter::empty(), &mut gaps),
            Err(InputError::InvalidReport)
        );
        summary
            .finish(
                [false, true].into_iter().map(|ambiguous| StreamEnd {
                    ambiguous,
                    response_ended: true,
                }),
                &mut gaps,
            )
            .unwrap();
        assert_eq!(summary.http_200_rpc_error_indexes, [0]);
        assert_eq!(summary.by_grpc_status[&14], 1);
        assert_eq!(summary.ambiguous, 1);
        assert_eq!(gaps, [1]);
        assert_eq!(
            (summary.client.completed, summary.client.spanning_frames),
            (2, 2)
        );
    }
}
