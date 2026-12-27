use super::{ExchangeSummary, Issue, Outcome, Subject, SubscriptionState};
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Position {
    pub connection_index: usize,
    pub event_index: usize,
    pub order: u32,
}

#[derive(Debug, Default, Serialize)]
pub struct Links {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscription_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publish_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_index: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Issue>,
}

#[derive(Debug, Serialize)]
pub struct Subscription {
    pub at: Position,
    pub sid: u32,
    pub epoch: u32,
    pub filter: Subject,
    pub queue: Option<u32>,
    pub state: SubscriptionState,
    pub max_messages: Option<u32>,
    pub end_order: Option<u32>,
    pub delivery_orders: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishKind {
    Plain,
    Request,
    Response,
}

#[derive(Debug, Serialize)]
pub struct Publish {
    pub at: Position,
    pub kind: PublishKind,
    pub subject: Subject,
    pub reply_subject: Option<Subject>,
    pub payload_bytes: u32,
    pub header_bytes: Option<u16>,
    pub request_index: Option<usize>,
    pub delivery_orders: Vec<u32>,
    // Multiple matching SIDs can receive the same response publication.
    pub first_requester_delivery_order: Option<u32>,
}

#[derive(Debug, Default, Serialize)]
pub struct Request {
    pub publish_index: usize,
    pub outcome: Outcome,
    pub terminal_order: Option<u32>,
    pub response_publish_orders: Vec<u32>,
    pub no_responder_orders: Vec<u32>,
    pub reply_orders: Vec<u32>,
    pub late_reply_orders: Vec<u32>,
}

impl ExchangeSummary {
    pub(super) fn publish_at(&self, order: u32) -> Option<usize> {
        self.publishes
            .binary_search_by_key(&order, |p| p.at.order)
            .ok()
    }
}
