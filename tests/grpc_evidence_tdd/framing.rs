use super::*;
use gewyvern::evidence::grpc::Partial;

#[test]
fn two_streams_and_directions_do_not_share_message_state_or_padding() {
    let report = diagnose(STREAMING).unwrap();
    assert_eq!(report.assessment, Assessment::Observed);
    let h = report.transport;
    assert_eq!(h.totals.client.data.padding_overhead_octets, 2);
    assert_eq!(h.totals.server.data.padding_overhead_octets, 1);
    assert_eq!(
        (
            h.totals.client.data.data_octets,
            h.totals.server.data.data_octets
        ),
        (19, 27)
    );
    let summary = report.exchange_summary.unwrap();
    assert_eq!(
        (
            summary.repeated_client,
            summary.repeated_server,
            summary.repeated_both
        ),
        (1, 1, 1)
    );
    assert_eq!(summary.http_200_rpc_errors, 1);
    let c = &summary.client;
    assert_eq!(
        (
            c.completed,
            c.compressed,
            c.spanning_frames,
            c.empty,
            c.message_octets
        ),
        (3, 1, 1, 1, 4)
    );
    let s = &summary.server;
    assert_eq!(
        (
            s.completed,
            s.compressed,
            s.spanning_frames,
            s.empty,
            s.message_octets
        ),
        (4, 1, 1, 2, 7)
    );
    let one = &summary.requests[0];
    let upload = &one.client.messages;
    assert_eq!(
        (
            upload[0].started_at,
            upload[0].header_at,
            upload[0].completed_at,
            upload[0].compressed
        ),
        (1, 6, 6, true)
    );
    assert_eq!((upload[1].started_at, upload[1].message_octets), (6, 0));
    let download = &one.server.messages;
    assert_eq!(
        (
            download[0].started_at,
            download[0].header_at,
            download[0].completed_at
        ),
        (5, 5, 10)
    );
    assert_eq!(
        download
            .iter()
            .map(|m| m.message_octets)
            .collect::<Vec<_>>(),
        [5, 2, 0]
    );
    assert_eq!(one.grpc_status, Some(8));
    assert_eq!(summary.requests[1].grpc_status, Some(0));
    assert_eq!(
        h.exchange_summary.unwrap().requests[0].request_end_at,
        Some(11)
    );
}

#[test]
fn every_pair_of_cuts_across_three_envelopes_preserves_message_counts_and_bytes() {
    // [5 + 3][5 + 0][5 + 2]. The marker belongs to the frame containing
    // the fifth prefix byte; a frame may start with a continuation.
    let boundaries = [(5, 3), (13, 0), (18, 2)];
    for a in 0..=20 {
        for b in a..=20 {
            let mut events = vec![open(1), sent(1), response(1, 200, false)];
            for (start, end) in [(0, a), (a, b), (b, 20)] {
                let lens = boundaries
                    .iter()
                    .filter(|(at, _)| start < *at && *at <= end)
                    .map(|p| p.1)
                    .collect::<Vec<_>>();
                let mut frame = data("server", 1, end - start, false, &lens);
                frame["frame"]["flow_controlled_octets"] = json!(end - start + 1);
                events.push(frame);
            }
            events.push(trailers(1, 0));
            let report = read(&trace(events));
            assert_eq!(
                report.assessment,
                Assessment::Observed,
                "cuts at {a} and {b}"
            );
            let s = report.exchange_summary.unwrap();
            assert_eq!(
                (
                    s.server.completed,
                    s.server.message_octets,
                    s.server.empty,
                    s.server.partial
                ),
                (3, 5, 1, 0)
            );
            let index = |position| 3 + usize::from(position > a) + usize::from(position > b);
            for (m, (header, len)) in s.requests[0].server.messages.iter().zip(boundaries) {
                assert_eq!(m.started_at, index(header - 4));
                assert_eq!(m.header_at, index(header));
                assert_eq!(m.completed_at, index(header + len));
                assert_eq!(m.message_octets, len);
            }
        }
    }
}

#[test]
fn an_empty_data_frame_is_not_an_empty_message_even_with_padding() {
    let mut pad = data("server", 1, 0, false, &[]);
    pad["frame"]["flow_controlled_octets"] = json!(256);
    let r = read(&trace(vec![
        open(1),
        data("client", 1, 0, true, &[]),
        response(1, 200, false),
        pad,
        data("server", 1, 5, false, &[0]),
        data("server", 1, 0, false, &[]),
        trailers(1, 0),
    ]));
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.transport.totals.server.data.flow_controlled_octets, 261);
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.client.completed, 0);
    assert_eq!(
        (s.server.completed, s.server.empty, s.server.spanning_frames),
        (1, 1, 0)
    );
    assert_eq!(s.requests[0].server.messages[0].started_at, 4);
}

#[test]
fn partial_prefix_and_u32_length_are_bounded_gaps_not_extra_messages() {
    let r = diagnose(PARTIAL).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0]);
    assert_eq!(r.transport.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.client.partial,
            s.server.partial,
            s.server.completed,
            s.server.empty
        ),
        (1, 1, 1, 1)
    );
    assert_eq!((s.status_ok, s.reset_without_status), (1, 1));
    assert!(matches!(
        s.requests[0].server.partial,
        Some(Partial::Prefix {
            started_at: 3,
            prefix_octets: 3
        })
    ));
    assert!(matches!(
        s.requests[1].client.partial,
        Some(Partial::Body {
            started_at: 6,
            header_at: 6,
            message_octets: u32::MAX,
            received_octets: 2,
            ..
        })
    ));
    assert!(s.requests[1].client.messages.is_empty());
    assert_eq!(s.requests[1].grpc_status, None);
}

#[test]
fn a_reset_freezes_the_partial_message_even_if_its_tail_arrives_during_another_rpc() {
    for (sender, peer) in [("client", "server"), ("server", "client")] {
        // Cut a three-octet message anywhere in the prefix or body. Stream 3
        // also has a split prefix when stream 1's tail and terminal code arrive.
        for cut in 1..8 {
            let (before, after): (&[u32], &[u32]) = if cut < 5 { (&[], &[3]) } else { (&[3], &[]) };
            let r = read(&trace(vec![
                open(1),
                response(1, 200, false),
                data(sender, 1, cut, false, before),
                open(3),
                sent(3),
                response(3, 200, false),
                data("server", 3, 4, false, &[]),
                reset(peer, 1, 8),
                data(sender, 1, 8 - cut, false, after),
                trailers(1, 13),
                data("server", 3, 3, false, &[2]),
                trailers(3, 0),
            ]));
            assert_eq!(r.assessment, Assessment::Gaps);
            let events = r.transport.observations[0].events.as_ref().unwrap();
            for late in &events[8..10] {
                assert_eq!(late.request_index, None);
                assert_eq!(late.issue, Some(Issue::AfterReset));
            }
            let s = r.exchange_summary.unwrap();
            assert_eq!(
                (s.reset_without_status, s.status_ok, s.status_error),
                (1, 1, 0)
            );
            assert_eq!(s.unlinked.len(), 1 + after.len());
            assert_eq!(s.unlinked.last().unwrap().grpc_status, Some(13));
            let stopped = &s.requests[0];
            assert_eq!(stopped.outcome, Outcome::ResetWithoutStatus);
            assert_eq!(stopped.grpc_status, None);
            let side = if sender == "client" {
                &stopped.client
            } else {
                &stopped.server
            };
            assert!(side.messages.is_empty());
            match side.partial.as_ref().unwrap() {
                Partial::Prefix { prefix_octets, .. } => assert_eq!(*prefix_octets, cut),
                Partial::Body {
                    received_octets, ..
                } => assert_eq!(*received_octets + 5, cut),
            }
            let messages = &s.requests[1].server.messages;
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0].started_at, 6);
            assert_eq!(messages[0].completed_at, 10);
            assert_eq!(messages[0].message_octets, 2);
            assert_eq!(s.requests[1].outcome, Outcome::StatusOk);
        }
    }
}

#[test]
fn prefix_markers_must_match_available_nonpadding_bytes_exactly() {
    for (first, second) in [
        (
            data("client", 1, 4, false, &[0]),
            data("client", 1, 1, true, &[]),
        ),
        (
            data("client", 1, 4, false, &[]),
            data("client", 1, 1, true, &[]),
        ),
        (
            data("client", 1, 8, false, &[8]),
            data("client", 1, 5, true, &[0]),
        ),
        (
            data("client", 1, 10, false, &[0]),
            data("client", 1, 0, true, &[]),
        ),
        (
            data("client", 1, 0, false, &[0]),
            data("client", 1, 5, true, &[]),
        ),
    ] {
        invalid(&trace(vec![open(1), first, second, immediate(1, 200, 0)]));
    }
}

#[test]
fn a_stream_credit_conflict_does_not_rewrite_message_lengths_or_status() {
    let r = read(&trace(vec![
        json!({"from":"client","frame":{"type":"settings_initial_window_size","initial_window_octets":4,"delta_octets":-65531}}),
        open(1),
        sent(1),
        response(1, 200, false),
        data("server", 1, 5, false, &[0]),
        trailers(1, 13),
    ]));
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.transport.exchange_summary.unwrap().credit_conflicts, 1);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.server.completed, s.http_200_rpc_errors), (1, 1));
}
