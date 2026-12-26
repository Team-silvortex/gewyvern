use super::lane::Lane;
use super::{
    Event, ExchangeSummary, Frame, Issue, Operation, Outcome, Position, Request, Side, Tag,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Socket {
    // Retain the highest epoch even after close: stale receipts must not
    // re-create a channel or consume a newer channel's sequence number.
    channels: BTreeMap<u16, (u32, Option<Channel>)>,
}

#[derive(Default)]
struct Channel {
    confirming: bool,
    publishes: Lane,
    deliveries: Lane,
    consumers: BTreeMap<u32, Option<usize>>,
}

impl Socket {
    pub fn observe(&mut self, at: Position, event: &mut Event, summary: &mut ExchangeSummary) {
        let incoming = event.marker.epoch;
        let (epoch, state) = self
            .channels
            .entry(event.marker.channel)
            .or_insert_with(|| {
                summary.channel_lifetimes += 1;
                (incoming, Some(Channel::default()))
            });
        if incoming > *epoch {
            if let Some(old) = state.take() {
                event.issues.push(Issue::MissingClose);
                old.retire(&mut summary.requests, None);
            }
            *epoch = incoming;
            *state = Some(Channel::default());
            summary.channel_lifetimes += 1;
        }
        let Some(channel) = state.as_mut().filter(|_| *epoch == incoming) else {
            event.issues.push(Issue::RetiredChannel);
            return;
        };
        if matches!(event.marker.frame, Frame::ChannelClose {}) {
            if let Some(old) = state.take() {
                old.retire(&mut summary.requests, Some(at.event_index));
            }
        } else {
            channel.observe(at, event, &mut summary.requests);
        }
    }
}

impl Channel {
    fn retire(self, requests: &mut [Request], close: Option<usize>) {
        self.publishes.retire(requests, close);
        self.deliveries.retire(requests, close);
        for index in self.consumers.into_values().flatten() {
            requests[index].retire(close);
        }
    }

    fn observe(&mut self, at: Position, event: &mut Event, requests: &mut Vec<Request>) {
        match event.marker.frame {
            Frame::BasicPublish {
                confirm_mode,
                publish_sequence,
                mandatory,
            } => {
                let state = self.publish_state(confirm_mode, publish_sequence, event);
                let op = Operation::Publish {
                    confirm_mode,
                    mandatory,
                    publish_sequence,
                    return_event_index: None,
                };
                let index = event.start(at, requests, op, state);
                if let Some(tag) = publish_sequence {
                    self.publishes.track(tag, index, requests, event);
                }
            }
            Frame::BasicReturn {
                publish_event_index,
                ..
            } => {
                event.returned(at, requests, publish_event_index);
            }
            Frame::BasicConsume {
                consumer_index,
                no_ack,
                no_wait,
            } => {
                let state = if no_wait {
                    Outcome::NoWait
                } else {
                    Outcome::Pending
                };
                let op = Operation::Consume {
                    consumer_index,
                    no_ack,
                    no_wait,
                };
                let index = event.start(at, requests, op, state);
                if let Some(previous) = self.consumers.get_mut(&consumer_index) {
                    if let Some(old) = previous.take()
                        && requests[old].outcome == Outcome::Pending
                    {
                        requests[old].outcome = Outcome::Ambiguous;
                    }
                    requests[index].outcome = Outcome::Ambiguous;
                    event.issues.push(Issue::ReusedConsumer);
                } else {
                    self.consumers.insert(consumer_index, Some(index));
                }
            }
            Frame::BasicConsumeOk { consumer_index } => {
                if let Some(&Some(i)) = self.consumers.get(&consumer_index)
                    && requests[i].outcome == Outcome::Pending
                {
                    requests[i].outcome = Outcome::ConsumeOk;
                    requests[i].response_event_index = Some(at.event_index);
                    event.request_indexes.push(i);
                } else {
                    event.issues.push(Issue::UnmatchedConsumeOk);
                }
            }
            Frame::BasicDeliver {
                consumer_index,
                delivery_tag,
                redelivered,
                redelivery_of,
            } => {
                let (consume_request_index, state) =
                    self.delivery_state(consumer_index, event, requests);
                let op = Operation::Delivery {
                    consumer_index,
                    consume_request_index,
                    delivery_tag,
                    redelivered,
                    redelivery_of_request_index: None,
                    redelivered_as_request_index: None,
                    requeue: None,
                };
                let index = event.start(at, requests, op, state);
                self.deliveries.track(delivery_tag, index, requests, event);
                if let Some(parent) = redelivery_of {
                    event.redelivery(parent, index, requests);
                }
            }
            Frame::BasicAck {
                from,
                delivery_tag,
                multiple,
            } => match from {
                Side::Broker => self.publishes.settle(
                    delivery_tag,
                    multiple,
                    Outcome::Confirmed,
                    None,
                    requests,
                    event,
                ),
                Side::Client => self.deliveries.settle(
                    delivery_tag,
                    multiple,
                    Outcome::DeliveryAcked,
                    None,
                    requests,
                    event,
                ),
            },
            Frame::BasicNack {
                from,
                delivery_tag,
                multiple,
                requeue,
            } => match from {
                // RabbitMQ specifies that the publisher ignores this requeue bit.
                Side::Broker => self.publishes.settle(
                    delivery_tag,
                    multiple,
                    Outcome::PublishNacked,
                    None,
                    requests,
                    event,
                ),
                Side::Client => self.deliveries.settle(
                    delivery_tag,
                    multiple,
                    Outcome::DeliveryNacked,
                    Some(requeue),
                    requests,
                    event,
                ),
            },
            Frame::BasicReject {
                delivery_tag,
                requeue,
            } => {
                self.deliveries.settle(
                    delivery_tag,
                    false,
                    Outcome::Rejected,
                    Some(requeue),
                    requests,
                    event,
                );
            }
            Frame::ChannelClose {} => {}
        }
    }

    fn publish_state(
        &mut self,
        confirms: bool,
        sequence: Option<Tag>,
        event: &mut Event,
    ) -> Outcome {
        if !confirms {
            if self.confirming {
                event.issues.push(Issue::ConfirmModeLost);
                return Outcome::MissingContext;
            }
            return Outcome::ConfirmNotRequested;
        }
        self.confirming = true;
        if sequence.is_none() {
            event.issues.push(Issue::MissingPublishSequence);
            return Outcome::MissingContext;
        }
        Outcome::Pending
    }

    fn delivery_state(
        &self,
        consumer: u32,
        event: &mut Event,
        requests: &[Request],
    ) -> (Option<usize>, Outcome) {
        if let Some(&Some(i)) = self.consumers.get(&consumer)
            && matches!(requests[i].outcome, Outcome::ConsumeOk | Outcome::NoWait)
            && let Operation::Consume { no_ack, .. } = requests[i].operation
        {
            return (
                Some(i),
                if no_ack {
                    Outcome::AutoAck
                } else {
                    Outcome::Pending
                },
            );
        }
        event.issues.push(Issue::UnknownConsumer);
        (None, Outcome::MissingContext)
    }
}
