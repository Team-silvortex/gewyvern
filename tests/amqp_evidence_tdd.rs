use gewyvern::evidence::Assessment;
use gewyvern::evidence::amqp::{
    Frame, InputError, Issue, MAX_REPORT_BYTES, Operation, Outcome, Report, Side, diagnose,
};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/fixtures/amqp-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

#[path = "amqp_evidence_tdd/channels.rs"]
mod channels;
#[path = "amqp_evidence_tdd/limits.rs"]
mod limits;
#[path = "amqp_evidence_tdd/redelivery.rs"]
mod redelivery;
#[path = "amqp_evidence_tdd/windows.rs"]
mod windows;

fn on(channel: u16, frame: Value) -> Value {
    json!({"channel":channel, "frame":frame})
}

fn publish(seq: u64) -> Value {
    json!({"type":"basic_publish","confirm_mode":true,"mandatory":true,"publish_sequence":seq.to_string()})
}

fn subscribe(consumer: u32, no_ack: bool) -> Value {
    json!({"type":"basic_consume","consumer_index":consumer, "no_ack":no_ack,"no_wait":true})
}

fn delivery(consumer: u32, tag: u64) -> Value {
    json!({"type":"basic_deliver","consumer_index":consumer,"delivery_tag":tag,"redelivered":false})
}

fn ack(from: &str, tag: u64, multiple: bool) -> Value {
    json!({"type":"basic_ack","from":from,"delivery_tag":tag,"multiple":multiple})
}

fn nack(from: &str, tag: u64, multiple: bool, requeue: bool) -> Value {
    json!({"type":"basic_nack","from":from,"delivery_tag":tag,"multiple":multiple,"requeue":requeue})
}

fn reject(tag: u64, requeue: bool) -> Value {
    json!({"type":"basic_reject","delivery_tag":tag,"requeue":requeue})
}

fn rows(connections: Vec<Vec<Value>>) -> Value {
    let rows: Vec<_> = connections
        .into_iter()
        .map(|events| json!({"events":events}))
        .collect();
    json!({"schema_version":1,"kind":"amqp091_exchange_trace","connections":rows})
}

fn read(input: &str) -> Report {
    let report = diagnose(input).unwrap();
    check_links(&report);
    report
}

fn run(events: Vec<Value>) -> Report {
    read(&rows(vec![events]).to_string())
}

// Every event-to-request edge is reversible and belongs to the same
// connection and channel lifetime. Only explicit redelivery edges cross rows.
fn check_links(report: &Report) {
    let s = report.exchange_summary.as_ref().unwrap();
    let mut starts = vec![0; s.requests.len()];
    let mut stops = starts.clone();
    let mut returns = starts.clone();
    assert_eq!(
        s.requests.len(),
        s.confirmed
            + s.publish_nacked
            + s.confirm_not_requested
            + s.consume_ok
            + s.no_wait
            + s.delivery_acked
            + s.delivery_nacked
            + s.rejected
            + s.auto_ack
            + s.closed_unresolved
            + s.superseded
            + s.pending
            + s.missing_context
            + s.ambiguous
    );
    assert_eq!(
        s.delivery_nacked + s.rejected,
        s.requeue_requested + s.without_requeue
    );
    for (conn, row) in report.observations.iter().enumerate() {
        for (j, event) in row.events.iter().enumerate() {
            assert_eq!(event.event_index, j);
            for &i in &event.request_indexes {
                let r = &s.requests[i];
                let m = &event.marker;
                assert_eq!(
                    (r.request_at.connection_index, r.channel, r.epoch),
                    (conn, m.channel, m.epoch)
                );
                if r.request_at.event_index == j {
                    starts[i] += 1;
                    assert!(matches!(
                        (&r.operation, m.frame),
                        (Operation::Publish { .. }, Frame::BasicPublish { .. })
                            | (Operation::Consume { .. }, Frame::BasicConsume { .. })
                            | (Operation::Delivery { .. }, Frame::BasicDeliver { .. })
                    ));
                } else if matches!(m.frame, Frame::BasicReturn { .. }) {
                    returns[i] += 1;
                    assert!(
                        matches!(r.operation, Operation::Publish { return_event_index:Some(k),..} if k==j)
                    );
                } else {
                    stops[i] += 1;
                    assert_eq!(r.response_event_index, Some(j));
                    assert!(r.request_at.event_index < j);
                    assert!(matches!(
                        (m.frame, r.outcome),
                        (
                            Frame::BasicAck {
                                from: Side::Broker,
                                ..
                            },
                            Outcome::Confirmed
                        ) | (
                            Frame::BasicNack {
                                from: Side::Broker,
                                ..
                            },
                            Outcome::PublishNacked
                        ) | (
                            Frame::BasicAck {
                                from: Side::Client,
                                ..
                            },
                            Outcome::DeliveryAcked
                        ) | (
                            Frame::BasicNack {
                                from: Side::Client,
                                ..
                            },
                            Outcome::DeliveryNacked
                        ) | (Frame::BasicReject { .. }, Outcome::Rejected)
                            | (Frame::BasicConsumeOk { .. }, Outcome::ConsumeOk)
                    ));
                }
            }
        }
    }
    for (i, r) in s.requests.iter().enumerate() {
        assert_eq!(starts[i], 1);
        assert_eq!(stops[i], usize::from(r.response_event_index.is_some()));
        assert_eq!(
            returns[i],
            usize::from(matches!(
                r.operation,
                Operation::Publish {
                    return_event_index: Some(_),
                    ..
                }
            ))
        );
        if let Operation::Delivery {
            consumer_index,
            consume_request_index,
            redelivery_of_request_index,
            redelivered_as_request_index,
            ..
        } = r.operation
        {
            if let Some(k) = consume_request_index {
                let registration = &s.requests[k];
                assert!(k < i);
                assert_eq!(
                    (
                        registration.request_at.connection_index,
                        registration.channel,
                        registration.epoch
                    ),
                    (r.request_at.connection_index, r.channel, r.epoch)
                );
                assert!(
                    matches!(registration.operation,Operation::Consume{consumer_index:c,..} if c==consumer_index)
                );
            }
            if let Some(k) = redelivery_of_request_index {
                assert!(k < i);
                assert!(
                    matches!(s.requests[k].operation,Operation::Delivery{requeue:Some(true),redelivered_as_request_index:Some(n),..} if n==i)
                );
            }
            if let Some(k) = redelivered_as_request_index {
                assert!(k > i);
                assert!(
                    matches!(s.requests[k].operation,Operation::Delivery{redelivery_of_request_index:Some(n),..} if n==i)
                );
            }
        }
    }
}
