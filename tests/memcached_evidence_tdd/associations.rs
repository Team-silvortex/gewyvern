use super::*;
use gewyvern::evidence::memcached::diagnose_with_client_completed;

#[test]
fn pipeline_prefixes_only_count_paired_replies_and_bound_silence_at_noop() {
    let input = fixture(PIPELINE);
    let events = input["connections"][0]["events"].as_array().unwrap();
    let replies = [6, 7, 8, 9, 14, 15, 16, 17];
    for end in 1..=events.len() {
        let count = replies.iter().filter(|&&i| i < end).count();
        let bounded = if end > 9 { 2 } else { 0 };
        let text = trace(json!(&events[..end])).to_string();
        let r = diagnose_with_client_completed(&text, count as u64).unwrap();
        let s = r.exchange_summary.unwrap();
        assert_eq!(
            r.completion_check.unwrap().absolute_difference,
            0,
            "end={end}"
        );
        assert_eq!(s.quiet_without_reply, bounded, "end={end}");
        assert_eq!(s.pending_requests, end - 2 * count - bounded, "end={end}");
        assert_eq!(
            r.assessment == Assessment::Observed,
            matches!(end, 10 | 18),
            "end={end}"
        );
        assert_eq!(r.incomplete, None);
    }
}

#[test]
fn pipelined_quiet_commands_do_not_consume_the_next_response() {
    let report = diagnose(PIPELINE).unwrap();
    assert_eq!(report.assessment, Assessment::Observed);
    let s = report.exchange_summary.unwrap();
    assert_eq!((s.requests, s.quiet_requests, s.paired_replies), (10, 7, 8));
    assert_eq!((s.quiet_without_reply, s.pending_requests), (2, 0));
    assert_eq!(s.pipelined_connection_indexes, [0]);
    assert_eq!(s.max_consecutive_requests, 6);
    assert_eq!(
        (report.totals.quiet_replies, report.totals.quiet_errors),
        (5, 3)
    );
    assert_eq!((report.totals.hits, report.totals.misses), (2, 1));
    let row = &report.observations[0];
    assert!(row.max_replies_per_segment.is_none());
    let t = row.exchange.as_ref().unwrap();
    assert_eq!(t.pipelines.len(), 2);
    assert_eq!(
        (t.pipelines[1].first_request_index, t.pipelines[1].requests),
        (10, 4)
    );
    for i in [0, 3] {
        assert_eq!(t.requests[i].state, State::QuietWithoutReply);
        assert_eq!(t.requests[i].boundary.unwrap().reply_index, 9);
        assert_eq!(t.requests[i].reply_index, None);
    }
    for (v, j) in row.replies.iter().zip([1, 4, 2, 5, 11, 10, 12, 13]) {
        let request = t.requests.iter().find(|r| r.request_index == j).unwrap();
        assert_eq!(v.request_index, Some(j));
        assert_eq!(request.operation, v.reply.operation);
        assert_eq!(request.reply_index, Some(v.event_index));
        assert_eq!(request.state, State::Replied);
    }
    assert_eq!(row.replies[2].next_success_index, Some(9));
    assert_eq!(row.replies[4].next_success_index, Some(17));
}

#[test]
fn tag_is_local_to_connection_and_operation_and_reusable_after_a_reply() {
    let r = diagnose(REUSE).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.exchange_summary.unwrap().paired_replies, 6);
    let replies = &r.observations[0].replies;
    assert_eq!(replies[0].request_index, Some(1));
    assert_eq!(replies[1].request_index, Some(0));
    assert_eq!(replies[2].request_index, Some(4));
    assert_eq!(replies[3].reply.entries, Some(19));
    let other = &r.observations[1].replies;
    assert_eq!(other[0].request_index, Some(0));
    assert_eq!(other[1].reply.result, "stored");
    assert_eq!(other[1].request_index, Some(2));
}

#[test]
fn wrong_operation_ambiguous_tags_and_other_connections_do_not_steal_replies() {
    let r = diagnose(UNRESOLVED).unwrap();
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.ambiguous_requests, s.ambiguous_replies), (2, 1));
    assert_eq!((s.pending_requests, s.unmatched_replies), (3, 2));
    assert_eq!((s.paired_replies, s.quiet_without_reply), (1, 0));
    let row = &r.observations[0];
    assert_eq!(row.replies[0].reply.result, "key_exists");
    assert_eq!(row.replies[0].request_index, None);
    assert_eq!(row.replies[1].request_index, None);
    assert_eq!(row.replies[2].request_index, Some(5));
    let t = row.exchange.as_ref().unwrap();
    assert_eq!(t.ambiguous_reply_indexes, [2]);
    assert_eq!(t.unmatched_reply_indexes, [4]);
    assert_eq!(t.requests[2].state, State::Pending);
    // SETQ follows the NOOP request, not its reply.
    assert_eq!(t.requests[4].state, State::Pending);
    assert!(t.requests[4].boundary.is_none());
    assert_eq!(r.observations[1].replies[0].request_index, None);
    assert_eq!(r.totals.errors, 1);
}

#[test]
fn an_error_unpaired_or_ambiguous_noop_cannot_bound_silence() {
    let quiet = json!({"type":"request","operation":"getq","tag":1});
    let noop = json!({"type":"request","operation":"noop","tag":2});
    let ok = json!({"type":"reply","operation":"noop","tag":2,"status":0});
    let err = json!({"type":"reply","operation":"noop","tag":2,"status":4});
    for events in [
        json!([quiet]),
        json!([quiet, noop]),
        json!([quiet, ok]),
        json!([quiet, noop, err]),
        json!([quiet, noop, noop, ok, ok]),
        json!([noop, quiet, ok]),
        json!([quiet,{"type":"request","operation":"get","tag":2},
            {"type":"reply","operation":"get","tag":2,"status":4}]),
    ] {
        let r = read(&trace(events));
        assert_eq!(r.assessment, Assessment::Gaps);
        let s = r.exchange_summary.unwrap();
        assert_eq!(s.quiet_without_reply, 0);
        assert!(s.pending_requests >= 1);
    }
    let r = read(&trace(json!([quiet, noop, ok])));
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.exchange_summary.unwrap().quiet_without_reply, 1);
    assert_eq!(
        (r.totals.replies, r.totals.hits, r.totals.misses),
        (1, 0, 0)
    );
}

#[test]
fn duplicated_replies_never_link_forward_and_collisions_never_guess_by_count() {
    let q = json!({"type":"request","operation":"addq","tag":42});
    let e = json!({"type":"reply","operation":"addq","tag":42,"status":2});
    let r = read(&trace(json!([e, q, e, e, q, q, e, e, q, e])));
    let t = r.observations[0].exchange.as_ref().unwrap();
    assert_eq!(t.unmatched_reply_indexes, [0, 3]);
    assert_eq!(t.ambiguous_reply_indexes, [6, 7, 9]);
    assert_eq!(t.requests[0].reply_index, Some(2));
    assert!(
        t.requests[1..]
            .iter()
            .all(|r| r.state == State::Ambiguous && r.reply_index.is_none())
    );
    assert_eq!(r.exchange_summary.unwrap().paired_replies, 1);
    assert_eq!(r.totals.quiet_errors, 6);
}

#[test]
fn multi_get_miss_is_one_observation_not_three_and_allows_later_tag_reuse() {
    let r = diagnose(include_str!(
        "../../docs/fixtures/memcached-evidence-multiget-synthetic.json"
    ))
    .unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.requests, s.paired_replies, s.quiet_without_reply),
        (6, 4, 2)
    );
    assert_eq!(
        (r.totals.hits, r.totals.empty_hits, r.totals.misses),
        (3, 1, 1)
    );
    let row = &r.observations[0];
    let requests = &row.exchange.as_ref().unwrap().requests;
    for i in [0, 2] {
        assert_eq!(requests[i].state, State::QuietWithoutReply);
        assert_eq!(requests[i].reply_index, None);
        let b = requests[i].boundary.unwrap();
        assert_eq!(
            (b.operation.name(), b.request_index, b.reply_index),
            ("getk", 3, 5)
        );
    }
    assert_eq!(row.replies[2].request_index, Some(6));
    assert_eq!(requests[4].reply_index, Some(8));
    assert!(requests[4].boundary.is_none());
}

#[test]
fn normal_get_ends_only_contiguous_quiet_reads_and_not_later_commands() {
    for op in ["setq", "getq", "gatq", "quitq"] {
        let input = trace(json!([
            {"type":"request","operation":op,"tag":0},
            {"type":"request","operation":"addq","tag":1},
            {"type":"request","operation":"getkq","tag":2},
            {"type":"request","operation":"get","tag":3},
            {"type":"request","operation":"getq","tag":4},
            {"type":"reply","operation":"get","tag":3,"status":0,"value_bytes":4}
        ]));
        let r = read(&input);
        assert_eq!(r.assessment, Assessment::Gaps);
        let s = r.exchange_summary.unwrap();
        assert_eq!((s.quiet_without_reply, s.pending_requests), (1, 3));
        let requests = &r.observations[0].exchange.as_ref().unwrap().requests;
        assert_eq!(requests[2].state, State::QuietWithoutReply);
        for i in [0, 1, 4] {
            assert_eq!(requests[i].state, State::Pending);
            assert!(requests[i].boundary.is_none());
        }
    }
}

#[test]
fn a_late_reply_after_a_confirmed_boundary_is_not_paired_retroactively() {
    let input = trace(json!([
        {"type":"request","operation":"addq","tag":8},
        {"type":"request","operation":"noop","tag":20},
        {"type":"request","operation":"quitq","tag":1},
        {"type":"request","operation":"noop","tag":21},
        {"type":"reply","operation":"noop","tag":21,"status":0},
        {"type":"reply","operation":"noop","tag":20,"status":0},
        {"type":"reply","operation":"addq","tag":8,"status":2}
    ]));
    let r = read(&input);
    assert_eq!(r.assessment, Assessment::Gaps);
    let row = &r.observations[0];
    let t = row.exchange.as_ref().unwrap();
    assert_eq!(t.requests[0].boundary.unwrap().reply_index, 4);
    assert_eq!(t.requests[2].state, State::Pending);
    assert_eq!(t.unmatched_reply_indexes, [6]);
    assert_eq!(row.replies[2].request_index, None);
    assert_eq!(r.totals.quiet_errors, 1);
}

#[test]
fn a_local_run_does_not_consume_the_prefix_or_rewind_a_newer_marker() {
    let report = read(&trace(json!([
        {"type":"request","operation":"setq","tag":1},
        {"type":"request","operation":"noop","tag":2},
        {"type":"request","operation":"getq","tag":3},
        {"type":"request","operation":"getkq","tag":4},
        {"type":"request","operation":"getkq","tag":4},
        {"type":"request","operation":"get","tag":5},
        {"type":"reply","operation":"get","tag":5,"status":1},
        {"type":"request","operation":"noop","tag":6},
        {"type":"request","operation":"setq","tag":7},
        {"type":"reply","operation":"noop","tag":6,"status":0},
        {"type":"reply","operation":"noop","tag":2,"status":0},
        {"type":"reply","operation":"getkq","tag":4,"status":1},
        {"type":"request","operation":"getq","tag":3},
        {"type":"reply","operation":"getq","tag":3,"status":0,"value_bytes":0}
    ])));
    let exchange = report.observations[0].exchange.as_ref().unwrap();
    let rows = &exchange.requests;
    // Membership in a run is independent of ownership of a reply.
    assert_eq!(rows[2].boundary.unwrap().reply_index, 6);
    assert_eq!(rows[3].state, State::Ambiguous);
    assert_eq!(rows[4].state, State::Ambiguous);
    assert_eq!(exchange.ambiguous_reply_indexes, [11]);
    // The newer NOOP reached the earlier write, not the later one.
    assert_eq!(rows[0].boundary.unwrap().reply_index, 9);
    assert_eq!(rows[1].reply_index, Some(10));
    assert_eq!(rows[7].state, State::Pending);
    assert_eq!(rows[8].reply_index, Some(13));
    let summary = report.exchange_summary.unwrap();
    assert_eq!(
        (summary.paired_replies, summary.quiet_without_reply),
        (4, 2)
    );
    assert_eq!(
        (summary.pending_requests, summary.ambiguous_requests),
        (1, 2)
    );
}
