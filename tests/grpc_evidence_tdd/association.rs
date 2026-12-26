use super::*;

#[test]
fn resets_stay_on_their_stream_and_preserve_an_earlier_terminal_response() {
    let r = diagnose(RESETS).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.reset_without_status,
            s.status_ok,
            s.status_error,
            s.http_200_rpc_errors
        ),
        (2, 1, 1, 1)
    );
    assert_eq!(json!(s.by_grpc_status), json!({"0":1,"7":1}));
    for (i, from, code, at) in [
        (0, Side::Client, 8, 6),
        (1, Side::Server, 7, 7),
        (2, Side::Server, 0, 10),
    ] {
        let reset = s.requests[i].reset.as_ref().unwrap();
        assert_eq!(
            (reset.from, reset.error_code, reset.event_index),
            (from, code, at)
        );
    }
    assert_eq!(s.requests[0].grpc_status, None);
    assert_eq!(s.requests[0].server.messages.len(), 1);
    assert_eq!(s.requests[1].http_status, None);
    assert_eq!(s.requests[2].grpc_status, Some(7));
    assert_eq!(s.requests[2].status_at, Some(9));
    assert_eq!(s.requests[3].connection_index, 1);
    assert_eq!(s.requests[3].stream_id, 1);
    assert_eq!(s.requests[3].outcome, Outcome::StatusOk);
    assert!(s.requests[3].reset.is_none());
    let transport = r.transport.exchange_summary.unwrap();
    assert_eq!(transport.requests[2].state, State::ResponseEndedThenReset);
    assert_eq!(transport.requests[2].request_end_at, None);
}

#[test]
fn reset_without_status_never_synthesizes_cancelled_or_unknown() {
    for from in ["client", "server"] {
        for code in [0, 1, 2, 7, 8, 11, 13, u32::MAX] {
            let r = read(&trace(vec![open(1), reset(from, 1, code)]));
            let s = r.exchange_summary.unwrap();
            assert_eq!(
                (s.reset_without_status, s.status_ok, s.status_error),
                (1, 0, 0)
            );
            assert_eq!(s.requests[0].outcome, Outcome::ResetWithoutStatus);
            assert!(s.requests[0].grpc_status_name.is_none());
            assert!(s.by_grpc_status.is_empty());
        }
    }
}

#[test]
fn late_replies_ambiguous_starts_and_orphans_never_claim_a_new_call() {
    let r = diagnose(UNRESOLVED).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1, 2]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.requests.len(),
            s.pending,
            s.ambiguous,
            s.reset_without_status,
            s.missing_status
        ),
        (5, 1, 1, 1, 2)
    );
    assert_eq!(
        (s.status_ok, s.status_error, s.http_200_rpc_errors),
        (0, 0, 0)
    );
    assert!(s.by_grpc_status.is_empty());
    assert!(s.requests.iter().all(|q| q.grpc_status.is_none()));
    assert_eq!(s.unlinked.len(), 4);
    for (marker, (i, j, code, why)) in s.unlinked.iter().zip([
        (0, 4, 0, Issue::AfterReset),
        (1, 0, 13, Issue::Unmatched),
        (1, 2, 0, Issue::Unmatched),
        (2, 2, 0, Issue::Unmatched),
    ]) {
        assert_eq!(
            (
                marker.connection_index,
                marker.event_index,
                marker.grpc_status
            ),
            (i, j, Some(code))
        );
        let event = &r.transport.observations[i].events.as_ref().unwrap()[j];
        assert_eq!(event.issue, Some(why));
        assert_eq!(
            (marker.from, marker.stream_id, marker.issue),
            (Side::Server, 1, why)
        );
        assert_eq!(event.request_index, None);
    }
}

#[test]
fn a_duplicate_trailer_cannot_replace_the_original_even_when_the_codes_disagree() {
    for (first, later) in [(0, 14), (13, 0), (7, 7)] {
        let r = read(&trace(vec![
            open(1),
            sent(1),
            response(1, 200, false),
            trailers(1, first),
            trailers(1, later),
            reset("server", 1, 0),
        ]));
        assert_eq!(r.assessment, Assessment::Gaps);
        let s = r.exchange_summary.unwrap();
        assert_eq!(s.requests[0].grpc_status, Some(first));
        assert_eq!(s.requests[0].status_at, Some(3));
        assert_eq!(s.unlinked[0].grpc_status, Some(later));
        assert_eq!(s.by_grpc_status.len(), 1);
        assert_eq!(s.by_grpc_status[&first], 1);
        assert_eq!(s.status_ok, usize::from(first == 0));
        assert_eq!(s.http_200_rpc_errors, usize::from(first != 0));
        assert_eq!(s.reset_without_status, 0);
    }
}

#[test]
fn invalid_stage_or_late_data_preserves_frame_facts_without_creating_rpc_messages() {
    let r = read(&trace(vec![
        open(1),
        sent(1),
        data("server", 1, 7, false, &[2]),
        response(1, 200, false),
        reset("server", 1, 8),
        data("server", 1, 7, false, &[2]),
        open(3),
        sent(3),
        response(3, 200, false),
        data("server", 3, 12, false, &[7]),
        trailers(3, 0),
    ]));
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.transport.totals.server.data.frames, 3);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.unlinked.len(),
            s.server.completed,
            s.status_ok,
            s.reset_without_status
        ),
        (2, 1, 1, 1)
    );
    assert!(s.requests[0].server.messages.is_empty());
    assert_eq!(s.requests[1].server.messages[0].message_octets, 7);
    for (marker, at) in s.unlinked.iter().zip([2, 5]) {
        assert_eq!(marker.event_index, at);
        assert_eq!(marker.stream_id, 1);
        assert_eq!(marker.message_headers[0].message_octets, 2);
    }
}

#[test]
fn goaway_and_informational_headers_cannot_complete_an_rpc() {
    let r = read(&trace(vec![
        open(1),
        sent(1),
        response(1, 103, false),
        json!({"from":"server","frame":{"type":"goaway","last_stream_id":1,"error_code":0}}),
    ]));
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.pending, 1);
    assert_eq!(s.requests[0].http_status, None);
    assert_eq!(s.requests[0].grpc_status, None);
    assert_eq!(
        r.transport.exchange_summary.unwrap().requests[0].informational_at,
        [2]
    );
}

#[test]
fn an_early_status_and_an_unfinished_upload_are_independent_facts() {
    let mut events = vec![open(1), immediate(1, 200, 7)];
    let r = read(&trace(events.clone()));
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.exchange_summary.unwrap().http_200_rpc_errors, 1);
    assert_eq!(r.transport.exchange_summary.unwrap().pending, 1);
    events.push(sent(1));
    let r = read(&trace(events));
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.exchange_summary.unwrap().requests[0].status_at, Some(1));
    assert_eq!(
        r.transport.exchange_summary.unwrap().requests[0].request_end_at,
        Some(2)
    );
}
