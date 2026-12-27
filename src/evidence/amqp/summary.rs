use super::{ExchangeSummary, Frame, Marker, Outcome, Position, Side, Tag, policy};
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

impl ExchangeSummary {
    pub(super) fn settle(&mut self, first: usize) -> bool {
        let mut gap = false;
        for i in first..self.requests.len() {
            let action = policy::compiled().summary(self.requests[i].outcome, None);
            self.apply(action);
            gap |= action.mark.is_some();
            let request = &self.requests[i];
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
        gap
    }
}
