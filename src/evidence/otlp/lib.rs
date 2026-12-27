//! Export marker correlation, independent of the underlying transport decoder.
mod exchange;
mod input;
mod policy;

pub use exchange::{Export, Marker, Response, SignalTotals, Unlinked, read};
pub use input::{Items, Position, Signal, Trace};
pub use policy::{Delivery, ExchangeSummary, Outcome};
use serde::Serialize;

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    InvalidRequest(usize),
    InvalidResponse(usize),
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

pub struct Resolved {
    pub link: Link,
    pub issue: Option<Issue>,
    pub empty_request: bool,
    pub empty_response: bool,
}

/// Only the validated transport can associate a reply with a request.
pub trait Projection {
    fn valid_position(&self, at: Position) -> bool;
    fn resolve(&self, at: Position, reply: bool) -> Result<Resolved, Issue>;
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;

#[cfg(test)]
mod tests {
    use super::*;
    use gewyvern_evidence::observations::Object;

    // The fixture has two rolling sockets with overlapping absolute positions.
    // Supply only transport observations, not a second HTTP implementation.
    struct Observed;

    impl Projection for Observed {
        fn valid_position(&self, at: Position) -> bool {
            matches!(
                at,
                Position::Transaction {
                    connection_index: 0..=1,
                    ..
                }
            )
        }

        fn resolve(&self, at: Position, _: bool) -> Result<Resolved, Issue> {
            let Position::Transaction {
                connection_index,
                socket_transaction_index,
            } = at
            else {
                return Err(Issue::WrongEvent);
            };
            let status = match (connection_index, socket_transaction_index) {
                (0, 17 | 19 | 21) | (1, 17) => 200,
                (0, 20) => 503,
                (1, 18) => 400,
                _ => return Err(Issue::NotRetained),
            };
            Ok(Resolved {
                link: Link {
                    request_at: at,
                    transaction_index: Some((socket_transaction_index - 17) as usize),
                    request_index: None,
                    http_status: Some(status),
                    http_response_complete: true,
                    grpc_status: None,
                    delivery: Delivery::http(Some(status)),
                },
                issue: None,
                empty_request: false,
                empty_response: false,
            })
        }
    }

    #[test]
    fn receipt_order_is_independent_of_the_projected_transport() {
        let text = include_str!("../../../docs/fixtures/otlp-evidence-http-synthetic.json");
        let Object(trace) = serde_json::from_str::<Object<Trace<'_>>>(text).unwrap();
        let mut gaps = vec![];
        let s = read(&Observed, trace, &mut gaps).unwrap();
        assert!(gaps.is_empty());
        assert_eq!(
            (s.transport_success, s.full_success, s.warning_only),
            (4, 2, 1)
        );
        assert_eq!((s.partial_rejection, s.all_rejected, s.failure), (1, 1, 2));
        assert_eq!(s.requests[0].accepted_items, Some(Items(3)));
        assert_eq!(s.requests[4].accepted_items, Some(Items(24)));
    }
}
