use gewyvern::evidence::Assessment;
use gewyvern::evidence::nats::{
    Event, Frame, InputError, Issue, Links, MAX_REPORT_BYTES, Outcome, Report, SubscriptionState,
    diagnose,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/fixtures/nats-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

#[path = "nats_evidence_tdd/capture.rs"]
mod capture;
#[path = "nats_evidence_tdd/limits.rs"]
mod limits;
#[path = "nats_evidence_tdd/replies.rs"]
mod replies;
#[path = "nats_evidence_tdd/subscriptions.rs"]
mod subscriptions;
#[path = "nats_evidence_tdd/windows.rs"]
mod windows;

fn fixture(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

fn at(order: u32, frame: Value) -> Value {
    json!({"order":order,"frame":frame})
}

fn trace(rows: Vec<Vec<Value>>) -> Value {
    let connections = rows
        .into_iter()
        .map(|events| json!({"events":events}))
        .collect::<Vec<_>>();
    json!({"schema_version":1,"kind":"nats_core_exchange_trace","connections":connections})
}

fn sub(sid: u32, filter: Value) -> Value {
    json!({"type":"subscribe","sid":sid,"filter":filter})
}

fn publish(subject: Value) -> Value {
    json!({"type":"publish","subject":subject,"payload_bytes":0})
}

fn msg(sid: u32, subject: Value, publish: u32) -> Value {
    json!({"type":"message","sid":sid,"subject":subject,"publish_order":publish,"payload_bytes":0})
}

fn run(rows: Vec<Vec<Value>>) -> Report {
    read(&trace(rows).to_string())
}

fn read(s: &str) -> Report {
    let report = diagnose(s).unwrap();
    if report.exchange_summary.is_some() {
        check_edges(&report);
    }
    report
}

fn link(report: &Report, order: u32) -> &Links {
    report
        .observations
        .iter()
        .flat_map(|row| &row.events)
        .find_map(|e| match e {
            Event::Exchange { marker, links, .. } if marker.order == order => Some(links),
            _ => None,
        })
        .expect("trace order")
}

// Check backward references independently of the expected totals in each case.
fn check_edges(report: &Report) {
    let s = report.exchange_summary.as_ref().unwrap();
    let mut events = BTreeMap::new();
    for (c, row) in report.observations.iter().enumerate() {
        for (j, event) in row.events.iter().enumerate() {
            let Event::Exchange {
                event_index,
                marker,
                links,
            } = event
            else {
                panic!("capture in trace")
            };
            assert_eq!(*event_index, j);
            assert!(
                events
                    .insert(marker.order, (c, j, &marker.frame, links))
                    .is_none()
            );
        }
    }
    let mut admitted = 0;
    for (index, p) in s.publishes.iter().enumerate() {
        let (socket, event, _, source) = events[&p.at.order];
        assert_eq!((socket, event), (p.at.connection_index, p.at.event_index));
        assert_eq!(source.publish_index, Some(index));
        let mut groups = BTreeSet::new();
        let mut subs = BTreeSet::new();
        for &order in &p.delivery_orders {
            let (c, _, frame, l) = events[&order];
            assert!(order > p.at.order);
            assert!(matches!(frame,Frame::Message {publish_order:Some(o),..} if *o==p.at.order));
            assert_eq!(l.publish_index, Some(index));
            let i = l.subscription_index.unwrap();
            let sub = &s.subscriptions[i];
            assert!(subs.insert(i));
            assert_eq!(sub.at.connection_index, c);
            assert!(sub.at.order < p.at.order);
            if let Some(q) = sub.queue {
                assert!(groups.insert(q));
            }
            admitted += 1;
        }
    }
    assert_eq!(admitted, s.queue_deliveries + s.ordinary_deliveries);
    for (index, sub) in s.subscriptions.iter().enumerate() {
        assert_eq!(events[&sub.at.order].3.subscription_index, Some(index));
        for &order in &sub.delivery_orders {
            let (c, _, frame, l) = events[&order];
            assert_eq!(c, sub.at.connection_index);
            assert_eq!(l.subscription_index, Some(index));
            assert!(
                matches!(frame,Frame::Message{sid,epoch,..}|Frame::NoResponders{sid,epoch,..}
                if (*sid,*epoch) == (sub.sid,sub.epoch))
            );
        }
    }
    for (index, req) in s.requests.iter().enumerate() {
        let requester = &s.publishes[req.publish_index];
        assert_eq!(requester.request_index, Some(index));
        let mut seen = BTreeSet::new();
        for &order in req.reply_orders.iter().chain(&req.late_reply_orders) {
            let (c, _, _, l) = events[&order];
            assert_eq!(requester.at.connection_index, c);
            assert_eq!(l.request_index, Some(index));
            let response = l.publish_index.unwrap();
            assert!(seen.insert(response));
            let p = &s.publishes[response];
            assert_eq!(p.first_requester_delivery_order, Some(order));
            assert_eq!(Some(&p.subject), requester.reply_subject.as_ref());
            assert_eq!(p.request_index, Some(index));
        }
    }
    assert_eq!(
        s.requests.len(),
        s.answered + s.no_responders + s.timed_out + s.pending
    );
}
