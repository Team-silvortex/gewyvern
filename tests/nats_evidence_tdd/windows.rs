use super::*;
use gewyvern::evidence::nats::{compare_received_replies, diagnose_with_client_completed};

fn reconcile(text: &str, completed: u64, replies: u64) {
    let r = diagnose_with_client_completed(text, completed).unwrap();
    let both = compare_received_replies(r, replies).unwrap();
    assert_eq!(both.report.completion_check.unwrap().absolute_difference, 0);
    assert_eq!(both.reply_receipt_check.absolute_difference, 0);
    assert!(both.report.incomplete.is_none());
}

#[test]
fn requester_receipts_and_terminal_notifications_advance_separately_at_each_prefix() {
    let input = fixture(sample!("requests"));
    for order in (1..=5).chain(10..=30) {
        let mut prefix = input.clone();
        for row in prefix["connections"].as_array_mut().unwrap() {
            row["events"]
                .as_array_mut()
                .unwrap()
                .retain(|e| e["order"].as_u64().unwrap() <= order);
        }
        // The second subscription at 18 receives the same response. The
        // distinct reply at 22 answers an already answered request. Only
        // the 503 at 26 ends another one. The reply at 30 is late.
        let completed = [17, 20, 26].iter().filter(|&&at| at <= order).count();
        let replies = [17, 20, 22].iter().filter(|&&at| at <= order).count();
        reconcile(&prefix.to_string(), completed as u64, replies as u64);
    }
}

#[test]
fn a_full_queue_delivery_window_is_not_a_request_window() {
    reconcile(&queue_window(), 0, 0);
    reconcile(&request_window(), 5440, 5440);
}

// Every socket publishes to the same subject. Each publication is
// received by just the next member of the group, not by its publisher.
fn queue_window() -> String {
    trace(
        (0..64)
            .map(|i| {
                let mut events = vec![at(
                    i,
                    json!({"type":"subscribe","sid":1,"filter":[1],"queue":7}),
                )];
                for round in 0..127 {
                    let base = 64 + 128 * round;
                    events.push(at(
                        base + i,
                        json!({"type":"publish","subject":[1],"payload_bytes":1048576}),
                    ));
                    events.push(at(
                        base + 64 + i,
                        json!({"type":"message","sid":1,"subject":[1],
                "payload_bytes":1048576,"publish_order":base+(i+63)%64}),
                    ));
                }
                events.push(at(16320 + i, json!({"type":"unsubscribe","sid":1})));
                events
            })
            .collect(),
    )
    .to_string()
}

// All 5,440 requests precede the first response. Reply subjects have a
// common prefix and responders are on different sockets from requesters.
fn request_window() -> String {
    trace((0..64).map(|i| {
        let mut events=vec![at(i,sub(1,json!([9,"*"])))];
        for j in 0..85 {
            let id=64*j+i;
            events.push(at(64+id,json!({"type":"publish","subject":[3],"payload_bytes":0,"reply_subject":[9,id]})));
        }
        for j in 0..85 {
            let id=64*j+i;
            events.push(at(5504+id,json!({"type":"response","subject":[9,5439-id],"payload_bytes":0})));
        }
        for j in 0..85 {
            let id=64*(84-j)+i;
            events.push(at(10944+64*j+i,msg(1,json!([9,id]),5504+5439-id)));
        }
        events
    }).collect()).to_string()
}

#[test]
fn full_queue_window_never_merges_equal_publications_and_counts_beyond_u32() {
    let text = queue_window();
    assert!(text.len() as u64 <= MAX_REPORT_BYTES);
    let r = read(&text);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.connections, 64);
    assert!(r.observations.iter().all(|row| row.events.len() == 256));
    assert_eq!(r.totals.payload_bytes, 8128 * 1_048_576_u64);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.publishes.len(), s.queue_deliveries, s.queue_conflicts),
        (8128, 8128, 0)
    );
    for (i, p) in s.publishes.iter().enumerate() {
        assert_eq!(
            p.delivery_orders,
            [(128 * (1 + i / 64) + (i + 1) % 64) as u32]
        );
    }
}

#[test]
fn full_inbox_window_returns_every_response_to_the_right_connection() {
    let text = request_window();
    assert!(text.len() as u64 <= MAX_REPORT_BYTES);
    let r = read(&text);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.answered, s.replies_received, s.pending), (5440, 5440, 0));
    for (i, req) in s.requests.iter().enumerate() {
        assert_eq!(req.response_publish_orders, [(10943 - i) as u32]);
        assert_eq!(
            req.reply_orders,
            [(10944 + 64 * (84 - i / 64) + i % 64) as u32]
        );
    }
}

#[test]
#[ignore = "local in-memory measurement, not a CI threshold"]
fn saved_window_profile() {
    for (name, text) in [
        ("fanout", sample!("fanout").to_owned()),
        ("queue", queue_window()),
        ("requests", request_window()),
    ] {
        let read = || {
            drop(std::hint::black_box(
                diagnose(std::hint::black_box(&text)).unwrap(),
            ))
        };
        read();
        let mut times = [0; 21];
        for t in &mut times {
            let start = std::time::Instant::now();
            read();
            *t = start.elapsed().as_nanos();
        }
        times.sort_unstable();
        println!("{name} bytes={} median_ns={}", text.len(), times[10]);
    }
}
