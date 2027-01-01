use super::*;
use gewyvern::evidence::http2::{Issue, Side, State};

fn client(frame: Value) -> Value {
    json!({"from":"client","frame":frame})
}
fn server(frame: Value) -> Value {
    json!({"from":"server","frame":frame})
}
fn request(id: u32, end: bool) -> Value {
    client(json!({"type":"request_headers","stream_id":id,"end_stream":end}))
}
fn response(id: u32, status: u16, end: bool) -> Value {
    server(json!({"type":"response_headers","stream_id":id,"status":status,"end_stream":end}))
}
fn data(id: u32, body: u32, flow: u32, end: bool) -> Value {
    json!({"type":"data","stream_id":id,"data_octets":body,"flow_controlled_octets":flow,"end_stream":end})
}
fn settings(size: i64, old: i64) -> Value {
    json!({"type":"settings_initial_window_size","initial_window_octets":size,"delta_octets":size-old})
}
fn trace(events: Vec<Value>) -> Value {
    json!({"schema_version":1,"kind":"http2_exchange_trace","connections":[{"events":events}]})
}

#[test]
fn only_unsettled_requests_have_pending_ends_and_equal_counts_cannot_clear_them() {
    use gewyvern::evidence::http2::{PendingEnds, diagnose_with_client_completed};

    let doc = trace(vec![
        request(1, false),
        response(1, 103, false),
        request(3, true),
        response(3, 200, false),
        request(5, false),
        response(5, 503, true),
        request(7, true),
        server(json!({"type":"rst_stream","stream_id":7,"error_code":8})),
        request(9, false),
        response(9, 204, true),
        server(json!({"type":"rst_stream","stream_id":9,"error_code":0})),
        request(11, true),
        response(11, 500, true),
        client(json!({"type":"rst_stream","stream_id":11,"error_code":8})),
        request(13, true),
        request(13, true),
    ]);
    let report = diagnose_with_client_completed(&doc.to_string(), 1).unwrap();
    assert_eq!(report.assessment, Assessment::Gaps);
    assert_eq!(report.gap_connection_indexes, [0]);
    assert_eq!(report.incomplete, None);
    assert!(report.counters.is_none());
    assert_eq!(report.completion_check.unwrap().absolute_difference, 0);
    let s = report.exchange_summary.unwrap();
    assert_eq!(
        (
            s.pending,
            s.reset,
            s.response_ended_then_reset,
            s.complete,
            s.ambiguous
        ),
        (3, 1, 1, 1, 1)
    );
    assert_eq!(s.requests[0].pending_ends, Some(PendingEnds::Both));
    assert_eq!(s.requests[1].pending_ends, Some(PendingEnds::Response));
    assert_eq!(s.requests[2].pending_ends, Some(PendingEnds::Request));
    for request in &s.requests[3..] {
        assert!(json!(request).get("pending_ends").is_none());
    }
    assert_eq!(s.requests[5].reset_at, Some(13));
}

#[test]
fn correcting_a_count_on_an_ordered_report_matches_a_fresh_read() {
    use gewyvern::evidence::http2::diagnose_with_client_completed;
    let empty = r#"{"schema_version":1,"kind":"http2_exchange_trace","connections":[]}"#;
    for (raw, observed, verdict) in [
        (UNRESOLVED, 1, Assessment::Gaps),
        (ORDERED, 2, Assessment::Observed),
        (empty, 0, Assessment::NoObservations),
    ] {
        let mut report = diagnose(raw).unwrap();
        assert_eq!(report.assessment, verdict);
        for n in [observed + 1, u64::MAX, observed, observed + 1, observed] {
            report = report.compare_ordered(n, |s, _| s.complete).unwrap();
            let fresh = diagnose_with_client_completed(raw, n).unwrap();
            assert_eq!(report.assessment, fresh.assessment, "count={n}");
            assert_eq!(json!(&report), json!(fresh));
        }
    }
}

#[test]
fn comparison_cannot_turn_unordered_frames_or_forged_totals_into_requests() {
    use gewyvern::evidence::http2::diagnose_with_client_completed;
    let mut doc = fixture(FLOW);
    doc["completion_check"] = json!({"relation":"equal","observed_completed":4});
    doc["exchange_summary"] = json!({"complete":4});
    doc["counters"]["admission_failures"] = json!(2);
    doc["incomplete"] = json!(true);
    let report = read(&doc);
    assert_eq!(report.assessment, Assessment::Gaps);
    assert!(report.gap_connection_indexes.is_empty());
    assert!(report.exchange_summary.is_none() && report.completion_check.is_none());
    assert_eq!(
        diagnose_with_client_completed(&doc.to_string(), 4).unwrap_err(),
        InputError::OrderedTraceRequired
    );

    let mut ordered = trace(vec![request(1, true), response(1, 200, true)]);
    ordered["completion_check"] = doc["completion_check"].take();
    assert_eq!(
        diagnose_with_client_completed(&ordered.to_string(), 4).unwrap_err(),
        InputError::InvalidReport
    );
}

#[test]
fn request_opening_order_does_not_determine_response_order_or_reset_the_peer() {
    let r = diagnose(ORDERED).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert!(r.scope_sha256.is_none() && r.incomplete.is_none());
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.peak_open_requests,
            s.multiplexed_connections,
            s.requests.len()
        ),
        (2, 1, 3)
    );
    assert_eq!(
        (
            s.complete,
            s.reset,
            s.association_issues,
            s.credit_conflicts
        ),
        (2, 1, 0, 0)
    );
    let a = &s.requests[0];
    assert_eq!(a.informational_at, [3]);
    assert_eq!(
        (
            a.stream_id,
            a.request_headers_at,
            a.status,
            a.response_headers_at,
            a.response_end_at
        ),
        (1, 1, Some(200), Some(4), Some(13))
    );
    assert_eq!(s.requests[1].response_end_at, Some(11));
    assert_eq!(s.requests[2].reset_at, Some(15));
    assert_eq!(s.requests[2].state, State::Reset);
    assert_eq!(s.requests[2].request_end_at, None);
    let events = r.observations[0].events.as_ref().unwrap();
    let change = events[6].modeled_credit_after.as_ref().unwrap();
    assert_eq!(change.connection_octets, 65511);
    let a = change.adjusted_streams.as_ref().unwrap();
    assert_eq!((a.open, a.negative, a.zero), (2, 1, 0));
    assert_eq!((a.lowest_stream_id, a.lowest_octets), (1, -14));
    assert_eq!((a.highest_stream_id, a.highest_octets), (3, 10));
    assert!(!change.conflict);
    for (n, idx) in [
        (0, None),
        (1, Some(0)),
        (2, Some(1)),
        (3, Some(0)),
        (6, None),
        (8, Some(1)),
        (9, Some(0)),
        (11, Some(1)),
        (12, Some(0)),
        (13, Some(0)),
        (15, Some(2)),
        (16, None),
    ] {
        assert_eq!(events[n].request_index, idx);
    }
    for (n, balance) in [(5, 8), (8, 3), (9, -1), (10, 0), (11, 0), (12, 1), (13, 0)] {
        let c = events[n].modeled_credit_after.as_ref().unwrap();
        assert_eq!(c.sender, Side::Server);
        assert_eq!(c.stream_octets, Some(balance));
    }
}

#[test]
fn settings_resize_only_open_senders_and_new_ids_start_at_the_new_limit() {
    let r = read(&trace(vec![
        client(settings(32, 65535)),
        request(1, true),
        request(3, true),
        response(1, 200, false),
        response(3, 200, false),
        server(data(1, 24, 24, false)),
        server(data(3, 10, 10, false)),
        client(settings(10, 32)),
        client(settings(24, 10)),
        client(settings(25, 24)),
        server(data(1, 1, 1, true)),
        client(settings(26, 25)),
        request(5, true),
        response(5, 204, true),
        request(7, true),
        response(7, 200, false),
        server(data(7, 26, 26, true)),
        client(json!({"type":"rst_stream","stream_id":3,"error_code":8})),
        client(settings(1, 26)),
    ]));
    assert_eq!(r.assessment, Assessment::Observed);
    let events = r.observations[0].events.as_ref().unwrap();
    let credit = |j: usize| events[j].modeled_credit_after.as_ref().unwrap();
    assert!(credit(0).adjusted_streams.is_none());
    for (j, low, high, negative, zero) in [(7, -14, 0, 1, 1), (8, 0, 14, 0, 1), (9, 1, 15, 0, 0)] {
        let a = credit(j).adjusted_streams.as_ref().unwrap();
        assert_eq!(
            (
                a.open,
                a.lowest_octets,
                a.highest_octets,
                a.negative,
                a.zero
            ),
            (2, low, high, negative, zero)
        );
        assert_eq!(credit(j).connection_octets, 65501);
    }
    assert_eq!(credit(10).stream_octets, Some(0));
    let remaining = credit(11).adjusted_streams.as_ref().unwrap();
    assert_eq!(
        (
            remaining.open,
            remaining.lowest_stream_id,
            remaining.lowest_octets
        ),
        (1, 3, 16)
    );
    assert_eq!(credit(16).stream_octets, Some(0));
    assert!(credit(18).adjusted_streams.is_none());
}

#[test]
fn a_grant_or_resize_cannot_silently_overflow_a_stream_or_connection_window() {
    let max = 2_147_483_647_u32;
    let grant =
        |id: u32| client(json!({"type":"window_update","stream_id":id,"increment_octets":max}));
    for events in [
        vec![request(1, true), grant(1), response(1, 204, true)],
        vec![request(1, true), grant(0), response(1, 204, true)],
        vec![
            client(settings(0, 65535)),
            request(1, true),
            grant(1),
            client(settings(1, 0)),
            response(1, 204, true),
        ],
    ] {
        let r = read(&trace(events));
        assert_eq!(r.assessment, Assessment::Gaps);
        let s = r.exchange_summary.unwrap();
        assert_eq!(
            (s.complete, s.association_issues, s.credit_conflicts),
            (1, 0, 1)
        );
        let events = r.observations[0].events.as_ref().unwrap();
        assert!(
            events[events.len() - 2]
                .modeled_credit_after
                .as_ref()
                .unwrap()
                .conflict
        );
    }
}

#[test]
fn unmatched_data_and_in_flight_grants_do_not_open_or_resurrect_stream_credit() {
    let r = read(&trace(vec![
        request(1, false),
        response(1, 200, true),
        client(json!({"type":"window_update","stream_id":1,"increment_octets":2147483647})),
        client(settings(3, 65535)),
        server(settings(0, 65535)),
        client(json!({"type":"rst_stream","stream_id":1,"error_code":8})),
        server(json!({"type":"window_update","stream_id":1,"increment_octets":2147483647})),
        server(data(1, 1, 1, false)),
        server(data(3, 2, 2, true)),
        server(settings(3, 0)),
        client(settings(4, 3)),
    ]));
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.response_ended_then_reset,
            s.association_issues,
            s.credit_conflicts
        ),
        (1, 2, 0)
    );
    let events = r.observations[0].events.as_ref().unwrap();
    let credit = |j: usize| events[j].modeled_credit_after.as_ref().unwrap();
    for j in [2, 6, 7, 8] {
        assert_eq!(credit(j).stream_octets, None);
    }
    assert_eq!(credit(8).connection_octets, 65532);
    assert_eq!(credit(4).adjusted_streams.as_ref().unwrap().zero, 1);
    for j in [3, 9, 10] {
        assert!(credit(j).adjusted_streams.is_none());
    }
    assert_eq!(events[7].issue, Some(Issue::AfterReset));
    assert_eq!(events[8].issue, Some(Issue::Unmatched));
}

#[test]
fn a_stream_only_grant_cannot_refill_the_connection() {
    let r = diagnose(CONNECTION).unwrap();
    let events = r.observations[0].events.as_ref().unwrap();
    let ledger = |i: usize| events[i].modeled_credit_after.as_ref().unwrap();
    assert_eq!(ledger(7).connection_octets, 0);
    assert_eq!(ledger(7).stream_octets, Some(32768));
    assert_eq!(ledger(8).connection_octets, 0);
    assert_eq!(ledger(8).stream_octets, Some(32786));
    assert_eq!(ledger(9).connection_octets, 13);
    assert_eq!(ledger(9).stream_octets, None);
    assert_eq!(ledger(10).connection_octets, 8);
    assert_eq!(ledger(11).connection_octets, 0);
    assert_eq!(r.exchange_summary.unwrap().complete, 2);
    let mut swapped = fixture(CONNECTION);
    swapped["connections"][0]["events"]
        .as_array_mut()
        .unwrap()
        .swap(9, 10);
    let r = read(&swapped);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.exchange_summary.unwrap().credit_conflicts, 1);
    let credit = r.observations[0].events.as_ref().unwrap()[9]
        .modeled_credit_after
        .as_ref()
        .unwrap();
    assert!(credit.conflict);
    assert_eq!(credit.connection_octets, -5);
}

#[test]
fn request_and_response_halves_consume_independent_credit_even_after_one_end() {
    let doc = trace(vec![
        client(settings(16, 65535)),
        server(settings(32, 65535)),
        request(1, false),
        response(1, 200, false),
        client(data(1, 24, 24, false)),
        server(settings(10, 32)),
        server(data(1, 16, 16, true)),
        server(json!({"type":"window_update","stream_id":1,"increment_octets":15})),
        client(data(1, 1, 1, true)),
    ]);
    let r = read(&doc);
    let req = &r.exchange_summary.as_ref().unwrap().requests[0];
    assert_eq!(
        (req.request_end_at, req.response_end_at, &req.state),
        (Some(8), Some(6), &State::Complete)
    );
    let events = r.observations[0].events.as_ref().unwrap();
    for (j, from, stream, conn) in [
        (4, Side::Client, 8, 65511),
        (6, Side::Server, 0, 65519),
        (7, Side::Client, 1, 65511),
        (8, Side::Client, 0, 65510),
    ] {
        let c = events[j].modeled_credit_after.as_ref().unwrap();
        assert_eq!(
            (c.sender, c.stream_octets, c.connection_octets),
            (from, Some(stream), conn)
        );
    }
    let mut no_end = doc;
    no_end["connections"][0]["events"]
        .as_array_mut()
        .unwrap()
        .pop();
    let r = read(&no_end);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.exchange_summary.unwrap().pending, 1);
}

#[test]
fn empty_data_ends_at_zero_but_padding_consumes_credit() {
    let doc = trace(vec![
        client(settings(0, 65535)),
        request(1, true),
        response(1, 200, false),
        server(data(1, 0, 0, true)),
    ]);
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.totals.server.data.frames, 1);
    assert_eq!(r.totals.server.data.flow_controlled_octets, 0);
    assert_eq!(r.totals.server.end_streams, 1);
    for cost in [1, 256] {
        let mut padded = doc.clone();
        padded["connections"][0]["events"][3] = server(data(1, 0, cost, true));
        let r = read(&padded);
        assert_eq!(r.assessment, Assessment::Gaps);
        assert_eq!(
            r.totals.server.data.padding_overhead_octets,
            u64::from(cost)
        );
        assert_eq!(r.exchange_summary.unwrap().credit_conflicts, 1);
    }
}

#[test]
fn a_late_response_cannot_revive_a_reset_or_claim_a_reused_id_on_another_socket() {
    let r = diagnose(UNRESOLVED).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.requests.len(),
            s.complete,
            s.reset,
            s.pending,
            s.association_issues
        ),
        (3, 1, 1, 1, 2)
    );
    assert_eq!(s.requests[0].status, None);
    assert_eq!(s.requests[1].status, Some(204));
    assert_eq!(s.requests[2].state, State::Pending);
    let first = &r.observations[0].events.as_ref().unwrap()[3];
    let other = &r.observations[1].events.as_ref().unwrap()[0];
    assert_eq!(first.issue, Some(Issue::AfterReset));
    assert_eq!(other.issue, Some(Issue::Unmatched));
    assert!(first.request_index.is_none() && other.request_index.is_none());
    let mut doc = fixture(UNRESOLVED);
    doc["connections"][1]["events"]
        .as_array_mut()
        .unwrap()
        .insert(0, request(1, true));
    let r = read(&doc);
    assert_eq!(r.gap_connection_indexes, [0]);
    assert_eq!(r.exchange_summary.unwrap().requests[3].connection_index, 1);
    assert_eq!(
        r.observations[1].events.as_ref().unwrap()[1].request_index,
        Some(3)
    );
}

#[test]
fn id_reuse_or_a_late_start_never_relabels_earlier_events() {
    let r = read(&trace(vec![
        request(1, true),
        request(1, false),
        response(1, 200, true),
        request(5, true),
        request(3, true),
        response(5, 500, true),
    ]));
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.requests.len(), s.ambiguous, s.complete, s.pending),
        (2, 1, 1, 0)
    );
    let e = r.observations[0].events.as_ref().unwrap();
    assert_eq!(e[1].issue, Some(Issue::StreamIdReuse));
    assert_eq!(e[2].issue, Some(Issue::Unmatched));
    assert_eq!(e[4].issue, Some(Issue::OutOfOrder));
    assert_eq!(s.requests[0].response_end_at, None);
    assert_eq!(s.requests[1].status, Some(500));
    for mut events in [
        vec![response(1, 200, true), request(1, true)],
        vec![request(1, true), response(1, 200, true), request(1, true)],
    ] {
        events.push(response(1, 204, true));
        let r = read(&trace(events));
        assert_eq!(r.assessment, Assessment::Gaps);
        assert!(
            r.observations[0]
                .events
                .as_ref()
                .unwrap()
                .last()
                .unwrap()
                .request_index
                .is_none()
        );
    }
}

#[test]
fn trailers_and_early_response_then_no_error_reset_keep_both_observed_facts() {
    let r = read(&trace(vec![
        request(1, false),
        response(1, 200, false),
        server(data(1, 2, 2, false)),
        server(json!({"type":"trailers","stream_id":1})),
        server(json!({"type":"rst_stream","stream_id":1,"error_code":0})),
        request(3, false),
        client(json!({"type":"trailers","stream_id":3})),
        response(3, 503, true),
    ]));
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    let t = &s.requests[0];
    assert_eq!(
        (t.status, t.response_end_at, t.reset_at, t.request_end_at),
        (Some(200), Some(3), Some(4), None)
    );
    assert_eq!(
        (
            s.complete,
            s.response_ended_then_reset,
            s.peak_open_requests
        ),
        (1, 1, 1)
    );
    assert_eq!(s.requests[1].request_end_at, Some(6));
    assert_eq!(s.requests[1].status, Some(503));
}

#[test]
fn out_of_stage_data_or_status_does_not_replace_the_final_headers() {
    let r = read(&trace(vec![
        request(1, true),
        server(data(1, 4, 4, false)),
        response(1, 200, false),
        response(1, 503, true),
        server(data(1, 0, 0, true)),
        server(data(1, 1, 1, true)),
    ]));
    let e = r.observations[0].events.as_ref().unwrap();
    for j in [1, 3] {
        assert_eq!(e[j].issue, Some(Issue::WrongStage));
    }
    assert_eq!(e[5].issue, Some(Issue::AfterEnd));
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.requests[0].status, Some(200));
    assert_eq!(s.requests[0].response_end_at, Some(4));
    assert_eq!(s.association_issues, 3);
    assert_eq!(r.assessment, Assessment::Gaps);
}
