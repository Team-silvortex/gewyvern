use super::*;

fn request(inbox: u32) -> Value {
    json!({"type":"publish","subject":[3],"reply_subject":[9,inbox],"payload_bytes":0})
}

fn response(inbox: u32) -> Value {
    json!({"type":"response","subject":[9,inbox],"payload_bytes":0})
}

fn unavailable(sid: u32, order: u32) -> Value {
    json!({"type":"no_responders","sid":sid,"request_order":order,"subject":[9,1],"status":503,"payload_bytes":0,"header_bytes":16})
}

#[test]
fn one_no_responders_notification_can_reach_two_subscriptions() {
    let report = run(vec![vec![
        at(1, sub(10, json!([9, 1]))),
        at(2, sub(20, json!([9, "*"]))),
        at(3, request(1)),
        at(4, unavailable(10, 3)),
        at(5, unavailable(20, 3)),
    ]]);
    assert_eq!(report.assessment, Assessment::Observed);
    let s = report.exchange_summary.as_ref().unwrap();
    assert_eq!(
        (
            s.no_responders,
            s.replies_received,
            report.totals.header_messages
        ),
        (1, 0, 2)
    );
    assert_eq!(s.requests[0].terminal_order, Some(4));
    assert_eq!(link(&report, 5).request_index, Some(0));
}

#[test]
fn a_response_publication_after_no_responders_is_contradictory_even_without_a_receipt() {
    let report = run(vec![
        vec![
            at(1, sub(1, json!([9, 1]))),
            at(2, request(1)),
            at(3, unavailable(1, 2)),
        ],
        vec![at(4, response(1))],
    ]);
    assert_eq!(report.assessment, Assessment::Gaps);
    assert_eq!(link(&report, 4).issues, [Issue::ConflictingTerminal]);
    let s = report.exchange_summary.unwrap();
    assert_eq!(
        (s.no_responders, s.responses_published, s.answered),
        (1, 1, 0)
    );
    assert!(s.requests[0].response_publish_orders.is_empty());
}

#[test]
fn reply_publication_is_neither_delivery_nor_an_extra_reply_for_each_sid() {
    let report = read(sample!("requests"));
    assert_eq!(report.assessment, Assessment::Observed);
    let s = report.exchange_summary.as_ref().unwrap();
    assert_eq!(
        (s.requests.len(), s.answered, s.timed_out, s.no_responders),
        (4, 2, 1, 1)
    );
    assert_eq!(
        (s.responses_published, s.replies_received, s.late_replies),
        (4, 3, 1)
    );
    assert_eq!(s.publishes[2].delivery_orders, [16, 17, 18]);
    assert_eq!(s.publishes[2].first_requester_delivery_order, Some(17));
    assert_eq!(s.requests[1].reply_orders, [17]);
    assert_eq!(s.requests[0].reply_orders, [20, 22]);
    assert_eq!(s.requests[0].terminal_order, Some(20));
    assert_eq!(s.requests[2].no_responder_orders, [26]);
    assert_eq!(s.requests[3].late_reply_orders, [30]);
    assert_eq!(s.requests[3].outcome, Outcome::TimedOut);
    assert_eq!(s.requests[3].terminal_order, Some(28));
    // Even a delivery to a known inbox is not by itself a response.
    assert_eq!(link(&report, 24).request_index, None);
}

#[test]
fn reused_inbox_never_redirects_a_late_response_to_the_fresh_request() {
    let report = read(sample!("reuse"));
    assert_eq!(report.gap_connection_indexes, [0, 1]);
    let s = report.exchange_summary.as_ref().unwrap();
    assert_eq!((s.answered, s.timed_out, s.pending), (1, 1, 2));
    assert_eq!(link(&report, 5).issues, [Issue::AmbiguousInbox]);
    assert_eq!(link(&report, 6).request_index, None);
    assert_eq!(s.requests[0].late_reply_orders, [8]);
    assert_eq!(s.requests[1].reply_orders, [10]);
    assert_eq!(s.requests[2].response_publish_orders, [12]);
    assert_eq!(s.requests[2].outcome, Outcome::Pending);
    assert_eq!(link(&report, 13).request_index, Some(2));
    assert_eq!(link(&report, 15).issues, [Issue::ReplyMismatch]);
    assert_eq!(link(&report, 17).issues, [Issue::WrongRequester]);
    assert_eq!(link(&report, 18).issues, [Issue::ReplyMismatch]);
    assert_eq!(s.requests[3].outcome, Outcome::Pending);
}

#[test]
fn distinct_inboxes_match_in_reverse_order_even_with_an_identical_service_subject() {
    let mut a = vec![at(0, sub(1, json!([9, "*"])))];
    let mut b = Vec::new();
    for i in 1..=80 {
        a.push(at(i, request(i)));
    }
    for i in 1..=80 {
        b.push(at(80 + i, response(81 - i)));
        a.push(at(160 + i, msg(1, json!([9, 81 - i]), 80 + i)));
    }
    let report = run(vec![b, a]);
    assert_eq!(report.assessment, Assessment::Observed);
    let s = report.exchange_summary.unwrap();
    assert_eq!(s.answered, 80);
    for (i, req) in s.requests.iter().enumerate() {
        assert_eq!(req.response_publish_orders, [160 - i as u32]);
        assert_eq!(req.reply_orders, [240 - i as u32]);
    }
}

#[test]
fn no_responders_requires_independent_status_and_no_contradictory_routing() {
    let mut h = publish(json!([9, 1]));
    h["header_bytes"] = json!(16);
    let mut message = msg(1, json!([9, 1]), 3);
    message["header_bytes"] = json!(16);
    let report = run(vec![vec![
        at(1, sub(1, json!([9, 1]))),
        at(2, request(1)),
        at(3, h),
        at(4, message),
        at(5, response(1)),
        at(6, unavailable(1, 2)),
        at(7, msg(1, json!([9, 1]), 5)),
        at(8, json!({"type":"timeout","request_order":2})),
        at(9, unavailable(1, 2)),
    ]]);
    let s = report.exchange_summary.as_ref().unwrap();
    assert_eq!((s.no_responders, s.answered, s.timed_out), (0, 1, 0));
    assert_eq!(s.requests[0].reply_orders, [7]);
    for order in [6, 8, 9] {
        assert_eq!(link(&report, order).issues, [Issue::ConflictingTerminal]);
    }
}

#[test]
fn explicit_wrong_request_never_falls_back_to_subject_and_future_references_stay_unlinked() {
    let response_to =
        |order| json!({"type":"response","request_order":order,"subject":[9,1],"payload_bytes":0});
    let report = run(vec![vec![
        at(1, sub(1, json!([9, 1]))),
        at(2, request(1)),
        at(3, publish(json!([2]))),
        at(4, response_to(3)),
        at(5, response_to(8)),
        at(6, response_to(4)),
        at(7, msg(1, json!([9, 1]), 4)),
        at(8, request(1)),
        at(9, response_to(2)),
        at(10, msg(1, json!([9, 1]), 9)),
        at(11, response(1)),
    ]]);
    for order in [4, 5, 6] {
        assert_eq!(link(&report, order).issues, [Issue::UnknownRequest]);
    }
    assert_eq!(link(&report, 11).issues, [Issue::AmbiguousInbox]);
    assert_eq!(link(&report, 7).request_index, None);
    let s = report.exchange_summary.unwrap();
    assert_eq!(s.requests[0].reply_orders, [10]);
    assert_eq!(s.requests[1].outcome, Outcome::Pending);
}
