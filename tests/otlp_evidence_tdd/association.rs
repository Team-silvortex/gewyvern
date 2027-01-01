use super::*;

#[test]
fn rolling_offsets_non_posts_orphans_and_other_signals_do_not_attach() {
    let r = diagnose(ROLLING).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.requests.len(), s.unknown, s.rejections_observed),
        (4, 3, 1)
    );
    assert_eq!(
        (
            s.partial_rejection,
            s.full_success,
            s.all_rejected,
            s.failure
        ),
        (0, 0, 0, 0)
    );
    assert_eq!(s.requests[0].link.transaction_index, Some(0));
    assert_eq!(s.requests[0].request_marker_index, 1);
    assert_eq!(s.requests[0].rejected_items, None);
    assert_eq!(s.requests[2].rejected_items, Some(Items(1)));
    assert_eq!(s.requests[3].link.delivery, Delivery::Pending);
    assert_eq!(
        s.unlinked.iter().map(|u| u.issue).collect::<Vec<_>>(),
        [
            Issue::NotRetained,
            Issue::NotPost,
            Issue::NoRequest,
            Issue::NotRetained,
            Issue::SignalMismatch
        ]
    );
}

#[test]
fn direct_http2_ack_requires_the_matching_response_end_not_interim_headers_or_data() {
    let r = diagnose(HTTP2).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.transport_success,
            s.full_success,
            s.partial_rejection,
            s.failure
        ),
        (2, 1, 1, 1)
    );
    assert_eq!(
        s.requests[0]
            .response
            .as_ref()
            .unwrap()
            .response_marker_index,
        1
    );
    assert_eq!(s.requests[1].accepted_items, Some(Items(7)));
    assert_eq!(s.requests[2].link.http_status, Some(429));
    for (at, why) in [
        (4, Issue::WrongEvent),
        (6, Issue::WrongStream),
        (7, Issue::WrongEvent),
        (8, Issue::WrongEvent),
    ] {
        let mut d = fixture(HTTP2);
        d["responses"][1]["at"]["event_index"] = json!(at);
        let r = read(&d);
        assert_eq!(r.assessment, Assessment::Gaps);
        let s = r.exchange_summary.unwrap();
        assert_eq!(s.unlinked[0].issue, why);
        assert_eq!(s.requests[0].outcome, Outcome::Unknown);
        assert_eq!(s.requests[1].outcome, Outcome::PartialRejection);
    }
}

#[test]
fn grpc_split_message_reverse_completion_and_same_id_on_a_new_socket_are_independent() {
    let r = diagnose(GRPC).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    let Transport::Grpc(g) = &r.transport else {
        unreachable!()
    };
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.requests.len(), s.http_200, s.grpc_ok, s.transport_success),
        (5, 5, 4, 4)
    );
    assert_eq!(
        (
            s.full_success,
            s.warning_only,
            s.partial_rejection,
            s.all_rejected,
            s.failure
        ),
        (2, 1, 1, 1, 1)
    );
    assert_eq!(s.http_200_grpc_error_indexes, [2]);
    assert_eq!(s.transport_success_with_rejections, [0, 4]);
    for (index, request, response, outcome) in [
        (0, 2, Some(2), Outcome::PartialRejection),
        (1, 4, Some(1), Outcome::FullSuccess),
        (2, 0, None, Outcome::Failure),
        (3, 3, Some(3), Outcome::FullSuccess),
        (4, 1, Some(0), Outcome::AllRejected),
    ] {
        let e = &s.requests[index];
        assert_eq!(e.link.request_index, Some(index));
        assert_eq!(e.request_marker_index, request);
        assert_eq!(
            e.response.as_ref().map(|p| p.response_marker_index),
            response
        );
        assert_eq!(e.outcome, outcome);
        let rpc = &g.exchange_summary.as_ref().unwrap().requests[index];
        assert_eq!(rpc.connection_index, e.link.request_at.connection());
        assert_eq!(rpc.grpc_status, e.link.grpc_status);
        if let Some(reply) = &e.response {
            let end = rpc.server.messages[0].completed_at;
            let events = g.transport.observations[rpc.connection_index]
                .events
                .as_ref()
                .unwrap();
            assert_eq!(events[end].request_index, Some(index));
            assert_eq!(json!(reply.at)["event_index"], end);
        }
    }
    assert_eq!(s.requests[2].link.grpc_status, Some(14));
    assert_eq!(s.requests[2].link.delivery, Delivery::GrpcError);
    assert_eq!(s.requests[2].rejected_items, None);
    assert_eq!(s.requests[0].accepted_items, Some(Items(8)));
    assert_eq!(s.requests[3].accepted_items, Some(Items(5)));
}

#[test]
fn resets_late_replies_missing_terminal_status_and_non_unary_calls_are_not_acks() {
    let r = diagnose(GAPS).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.http_200, s.transport_success, s.full_success, s.unknown),
        (5, 3, 1, 4)
    );
    assert_eq!(s.requests[0].link.delivery, Delivery::Reset);
    assert!(!s.requests[0].link.http_response_complete);
    assert_eq!(s.requests[1].accepted_items, Some(Items(11)));
    assert_eq!(s.requests[2].issue, Some(Issue::NotUnary));
    assert_eq!(s.requests[3].link.delivery, Delivery::MissingGrpcStatus);
    assert_eq!(s.requests[4].issue, Some(Issue::NotUnary));
    assert_eq!(
        s.unlinked.iter().map(|u| u.issue).collect::<Vec<_>>(),
        [
            Issue::AfterReset,
            Issue::UnexpectedResponse,
            Issue::NotUnary
        ]
    );
    assert!(s.transport_success_with_rejections.is_empty());
}

#[test]
fn a_grpc_body_marker_cannot_stand_in_for_the_status_and_vice_versa() {
    for (at, why) in [
        (6, Issue::WrongEvent),
        (7, Issue::WrongEvent),
        (9, Issue::WrongStream),
        (13, Issue::WrongEvent),
    ] {
        let mut doc = fixture(GRPC);
        doc["responses"][2]["at"]["event_index"] = json!(at);
        let r = read(&doc);
        let s = r.exchange_summary.unwrap();
        assert_eq!(r.assessment, Assessment::Gaps);
        assert_eq!(s.unlinked[0].issue, why);
        assert_eq!(s.requests[0].issue, Some(Issue::MissingResponse));
        assert_eq!(s.requests[0].rejected_items, None);
        assert_eq!(s.transport_success_with_rejections, [4]);
    }
    for code in 1..=16 {
        let mut doc = fixture(GRPC);
        doc["source"]["connections"][0]["events"][13]["grpc_status"] = json!(code);
        let s = read(&doc).exchange_summary.unwrap();
        assert_eq!(s.requests[0].outcome, Outcome::Failure);
        assert_eq!(s.requests[0].accepted_items, None);
        assert_eq!(s.unlinked[0].issue, Issue::UnexpectedResponse);
        assert_eq!(s.http_200_grpc_error_indexes, [0, 2]);
    }
}

#[test]
fn a_reset_after_an_observed_receipt_cannot_erase_it_or_complete_an_unfinished_upload() {
    let mut doc = fixture(GRPC);
    let events = doc["source"]["connections"][0]["events"]
        .as_array_mut()
        .unwrap();
    events
        .push(json!({"from":"server","frame":{"type":"rst_stream","stream_id":1,"error_code":0}}));
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(
        r.exchange_summary.unwrap().requests[0].outcome,
        Outcome::PartialRejection
    );
    doc["source"]["connections"][0]["events"][1]["frame"]["end_stream"] = json!(false);
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.requests[0].issue, Some(Issue::IncompleteUpload));
    assert!(s.requests[0].accepted_items.is_none());
}

#[test]
fn a_late_upload_cannot_retroactively_justify_an_earlier_ack() {
    for (sample, bytes, before_status) in [(HTTP2, 4, false), (GRPC, 35, false), (GRPC, 35, true)] {
        let mut doc = fixture(sample);
        let events = doc["source"]["connections"][0]["events"]
            .as_array_mut()
            .unwrap();
        let mut tail = events[3].clone();
        let frame = &mut events[3]["frame"];
        let remaining = frame["data_octets"].as_u64().unwrap() - bytes;
        frame["data_octets"] = json!(remaining);
        frame["flow_controlled_octets"] = json!(remaining);
        frame["end_stream"] = json!(false);
        tail["frame"]["data_octets"] = json!(bytes);
        tail["frame"]["flow_controlled_octets"] = json!(bytes);
        if tail.get("message_headers").is_some() {
            tail["message_headers"] = json!([]);
        }
        events.push(tail);
        if before_status {
            // Stream 3: reply message at 9, last upload bytes at 10, status at 11.
            events.swap(10, 14);
        }
        let r = read(&doc);
        let s = r.exchange_summary.unwrap();
        let request = &s.requests[1];
        assert_eq!(request.link.delivery, Delivery::Success);
        assert_eq!(request.outcome, Outcome::Unknown);
        assert!(request.accepted_items.is_none() && request.rejected_items.is_none());
        assert_eq!(request.issue, Some(Issue::IncompleteUpload));
        assert_eq!(s.unlinked[0].issue, Issue::IncompleteUpload);
        assert_eq!(r.gap_connection_indexes, [0]);
        assert_eq!(
            s.requests[0].outcome,
            if sample == HTTP2 {
                Outcome::FullSuccess
            } else {
                Outcome::PartialRejection
            }
        );
    }
}

#[test]
fn conflicting_http_status_and_non_unary_uploads_cannot_confirm_acceptance() {
    let mut doc = fixture(GRPC);
    doc["source"]["connections"][0]["events"][6]["frame"]["status"] = json!(503);
    let s = read(&doc).exchange_summary.unwrap();
    assert_eq!(s.requests[0].link.delivery, Delivery::UnexpectedStatus);
    // A linked OK is still observed even when the HTTP status disagrees.
    assert_eq!((s.grpc_ok, s.transport_success), (4, 3));
    assert_eq!(s.requests[0].outcome, Outcome::Unknown);
    assert_eq!(s.unlinked[0].issue, Issue::UnexpectedResponse);
    let mut doc = fixture(GRPC);
    let upload = &mut doc["source"]["connections"][0]["events"][1];
    upload["message_headers"] = json!([
        {"compressed":false,"message_octets":30},
        {"compressed":false,"message_octets":29}
    ]);
    let s = read(&doc).exchange_summary.unwrap();
    assert_eq!(s.requests[0].issue, Some(Issue::NotUnary));
    assert_eq!(s.unlinked[0].issue, Issue::NotUnary);
    assert_eq!(s.requests[0].outcome, Outcome::Unknown);
    assert_eq!(s.requests[1].outcome, Outcome::FullSuccess);
}

#[test]
fn coverage_counters_and_stale_summaries_are_not_export_markers() {
    let mut doc = single_http(200);
    doc["source"]["timing_summary"] = json!({"completed_requests":999});
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert!(r.gap_connection_indexes.is_empty());
    assert_eq!(r.exchange_summary.unwrap().requests.len(), 1);
    let mut doc = single_http(200);
    doc["source"]["incomplete"] = json!(true);
    doc["source"]["counters"]["admission_failures"] = json!(2);
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert!(r.gap_connection_indexes.is_empty());
    assert_eq!(
        r.exchange_summary.unwrap().requests[0].accepted_items,
        Some(Items(3))
    );
}

#[test]
fn annotation_permutations_preserve_request_positions_and_verdicts() {
    for sample in [HTTP, HTTP2, GRPC] {
        let mut value = fixture(sample);
        let summary = |d: &Value| {
            let mut s = json!(read(d).exchange_summary.unwrap());
            for r in s["requests"].as_array_mut().unwrap() {
                r.as_object_mut().unwrap().remove("request_marker_index");
                if let Some(reply) = r["response"].as_object_mut() {
                    reply.remove("response_marker_index");
                }
            }
            s
        };
        let original = summary(&value);
        for _ in 0..value["requests"].as_array().unwrap().len() {
            value["requests"].as_array_mut().unwrap().rotate_left(1);
            for _ in 0..value["responses"].as_array().unwrap().len() {
                value["responses"].as_array_mut().unwrap().rotate_left(1);
                assert_eq!(summary(&value), original);
            }
        }
    }
}
