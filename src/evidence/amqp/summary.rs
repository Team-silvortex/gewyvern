use super::{Frame, Marker, Position, Side, Tag};
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub publishes: usize,
    pub returns: usize,
    pub consumes: usize,
    pub consume_oks: usize,
    pub deliveries: usize,
    pub redelivered_flags: usize,
    pub broker_acks: usize,
    pub broker_nacks: usize,
    pub client_acks: usize,
    pub client_nacks: usize,
    pub client_rejects: usize,
    pub channel_closes: usize,
}

impl Counts {
    pub(super) fn count(&mut self, frame: Frame) {
        match frame {
            Frame::BasicPublish { .. } => self.publishes += 1,
            Frame::BasicReturn { .. } => self.returns += 1,
            Frame::BasicConsume { .. } => self.consumes += 1,
            Frame::BasicConsumeOk { .. } => self.consume_oks += 1,
            Frame::BasicDeliver { redelivered, .. } => {
                self.deliveries += 1;
                self.redelivered_flags += usize::from(redelivered);
            }
            Frame::BasicAck {
                from: Side::Broker, ..
            } => self.broker_acks += 1,
            Frame::BasicNack {
                from: Side::Broker, ..
            } => self.broker_nacks += 1,
            Frame::BasicAck {
                from: Side::Client, ..
            } => self.client_acks += 1,
            Frame::BasicNack {
                from: Side::Client, ..
            } => self.client_nacks += 1,
            Frame::BasicReject { .. } => self.client_rejects += 1,
            Frame::ChannelClose {} => self.channel_closes += 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    RetiredChannel,
    MissingClose,
    ConfirmModeLost,
    MissingPublishSequence,
    ReusedConsumer,
    UnmatchedConsumeOk,
    UnknownConsumer,
    DuplicateTag,
    NonMonotonicTag,
    UnknownTag,
    AlreadySettled,
    NoAckExpected,
    AmbiguousTag,
    NoOutstandingDeliveries,
    UnlinkedReturn,
    InvalidRedeliveryLink,
    RepeatedRedeliveryLink,
}

#[derive(Debug, Serialize)]
pub struct Event {
    pub event_index: usize,
    #[serde(flatten)]
    pub marker: Marker,
    pub request_indexes: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Issue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pending,
    Confirmed,
    PublishNacked,
    ConfirmNotRequested,
    ConsumeOk,
    NoWait,
    DeliveryAcked,
    DeliveryNacked,
    Rejected,
    AutoAck,
    ClosedUnresolved,
    Superseded,
    Ambiguous,
    MissingContext,
}

impl Outcome {
    pub(super) fn unresolved(self) -> bool {
        matches!(
            self,
            Self::Pending
                | Self::ClosedUnresolved
                | Self::Superseded
                | Self::Ambiguous
                | Self::MissingContext
        )
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    Publish {
        confirm_mode: bool,
        mandatory: bool,
        publish_sequence: Option<Tag>,
        return_event_index: Option<usize>,
    },
    Consume {
        consumer_index: u32,
        no_ack: bool,
        no_wait: bool,
    },
    Delivery {
        consumer_index: u32,
        consume_request_index: Option<usize>,
        delivery_tag: Tag,
        redelivered: bool,
        redelivery_of_request_index: Option<usize>,
        redelivered_as_request_index: Option<usize>,
        requeue: Option<bool>,
    },
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub request_at: Position,
    pub channel: u16,
    pub epoch: u32,
    #[serde(flatten)]
    pub operation: Operation,
    pub outcome: Outcome,
    pub response_event_index: Option<usize>,
    pub close_event_index: Option<usize>,
}

#[derive(Debug, Default, Serialize)]
pub struct ExchangeSummary {
    pub requests: Vec<Request>,
    pub channel_lifetimes: usize,
    pub confirmed: usize,
    pub publish_nacked: usize,
    pub confirm_not_requested: usize,
    pub linked_returns: usize,
    pub confirmed_returns: usize,
    pub consume_ok: usize,
    pub no_wait: usize,
    pub delivery_acked: usize,
    pub delivery_nacked: usize,
    pub rejected: usize,
    pub auto_ack: usize,
    pub requeue_requested: usize,
    pub without_requeue: usize,
    pub linked_redeliveries: usize,
    pub pending: usize,
    pub closed_unresolved: usize,
    pub superseded: usize,
    pub missing_context: usize,
    pub ambiguous: usize,
    pub events_with_issues: usize,
}

impl ExchangeSummary {
    pub(super) fn finish(&mut self) {
        for request in &self.requests {
            match request.outcome {
                Outcome::Pending => self.pending += 1,
                Outcome::ClosedUnresolved => self.closed_unresolved += 1,
                Outcome::Superseded => self.superseded += 1,
                Outcome::Ambiguous => self.ambiguous += 1,
                Outcome::MissingContext => self.missing_context += 1,
                Outcome::Confirmed => self.confirmed += 1,
                Outcome::PublishNacked => self.publish_nacked += 1,
                Outcome::ConfirmNotRequested => self.confirm_not_requested += 1,
                Outcome::ConsumeOk => self.consume_ok += 1,
                Outcome::NoWait => self.no_wait += 1,
                Outcome::DeliveryAcked => self.delivery_acked += 1,
                Outcome::DeliveryNacked => self.delivery_nacked += 1,
                Outcome::Rejected => self.rejected += 1,
                Outcome::AutoAck => self.auto_ack += 1,
            }
            match request.operation {
                Operation::Publish {
                    return_event_index: Some(_),
                    ..
                } => {
                    self.linked_returns += 1;
                    self.confirmed_returns += usize::from(request.outcome == Outcome::Confirmed);
                }
                Operation::Delivery {
                    requeue,
                    redelivery_of_request_index,
                    ..
                } => {
                    self.linked_redeliveries += usize::from(redelivery_of_request_index.is_some());
                    self.requeue_requested += usize::from(requeue == Some(true));
                    self.without_requeue += usize::from(requeue == Some(false));
                }
                _ => {}
            }
        }
    }
}
