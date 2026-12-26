//! Projections only: use archived outcomes and events, synthetic socket
//! identities, and synthetic segment metadata where the archive omits it.
//! The campaign summaries themselves are not capture input.
use super::*;

const CLI: &str =
    include_str!("../../docs/fixtures/gewyvern_memcached_cli_linux_x86_64_20261127.json");
const COUNTERS: &str =
    include_str!("../../docs/fixtures/gewyvern_memcached_counters_linux_x86_64_20261202.json");
const MUTATIONS: &str = include_str!(
    "../../docs/fixtures/gewyvern_memcached_quiet_mutations_linux_x86_64_20261202.json"
);
const CASES: [&str; 8] = [
    include_str!("../../docs/fixtures/gewyvern_memcached_flush_linux_x86_64_20261202.json"),
    include_str!("../../docs/fixtures/gewyvern_memcached_keyed_get_linux_x86_64_20261202.json"),
    include_str!("../../docs/fixtures/gewyvern_memcached_quiet_concat_linux_x86_64_20261202.json"),
    include_str!(
        "../../docs/fixtures/gewyvern_memcached_quiet_counters_linux_x86_64_20261202.json"
    ),
    MUTATIONS,
    include_str!("../../docs/fixtures/gewyvern_memcached_quit_linux_x86_64_20261203.json"),
    include_str!("../../docs/fixtures/gewyvern_memcached_stat_linux_x86_64_20261202.json"),
    include_str!("../../docs/fixtures/gewyvern_memcached_touch_linux_x86_64_20261202.json"),
];

fn project(case: &Value, stats: &Value, exit: &Value) -> Report {
    let mut v = fixture(BACKEND);
    let incomplete = exit == 3;
    v["incomplete"] = json!(incomplete);
    if case["counters"].is_object() {
        v["counters"] = case["counters"].clone();
    }
    if case["connections"] == 0 {
        v["connections"] = json!([]);
        let r = read(&v);
        assert_eq!(r.assessment, Assessment::Gaps);
        assert_eq!(r.counters.as_ref().unwrap().unanchored_payload_packets, 1);
        return r;
    }
    let events = if let Some(e) = case.get("repeated_event") {
        vec![e.clone(); case["event_count"].as_u64().unwrap() as usize]
    } else {
        case["events"].as_array().unwrap().clone()
    };
    let frames: u64 = events
        .iter()
        .map(|e| 1 + e["entries"].as_u64().unwrap_or(0))
        .sum();
    let peak = &stats["max_replies_per_segment"];
    let peak = peak
        .as_u64()
        .or_else(|| peak["final-1"].as_u64())
        .unwrap_or(u64::from(frames != 0));
    let segments = stats["server_payload_segments"]
        .as_u64()
        .unwrap_or_else(|| frames.div_ceil(peak.max(1)).max(u64::from(incomplete)));
    v["connections"].as_array_mut().unwrap().truncate(1);
    let row = &mut v["connections"][0];
    row["outcome"] = case["outcome"].clone();
    row["events"] = json!(events);
    row["server_payload_segments"] = json!(segments);
    row["max_replies_per_segment"] = json!(peak);
    let r = read(&v);
    let expected = if incomplete {
        Assessment::Gaps
    } else if events.is_empty() {
        Assessment::NoObservations
    } else {
        Assessment::Observed
    };
    assert_eq!(r.assessment, expected);
    assert_eq!(r.totals.replies, events.len());
    assert!(r.exchange_summary.is_none());
    for (view, event) in r.observations[0].replies.iter().zip(events) {
        assert_eq!(json!(view.reply), event);
        assert!(view.request_index.is_none());
    }
    r
}

#[test]
fn three_archived_runs_keep_their_original_outcomes_and_batch_peaks() {
    assert!(diagnose(CLI).is_err());
    let archive = fixture(CLI);
    let cases = archive["scenarios"].as_object().unwrap();
    let runs = archive["runs"].as_object().unwrap();
    assert_eq!((runs.len(), cases.len()), (3, 9));
    for run in runs.values() {
        for (name, case) in cases {
            let r = project(case, &run[name], &case["exit_code_checked_by_test"]);
            assert_eq!(json!(r.totals.replies), case["event_count"]);
            if name == "version" {
                // This campaign predates VERSION decoding.
                assert_eq!(r.observations[0].outcome, "unsupported_type");
            }
        }
    }
}

#[test]
fn later_archives_cover_quiet_errors_misses_series_and_no_reply_sockets() {
    let counter = fixture(COUNTERS);
    assert!(diagnose(COUNTERS).is_err());
    let case = &counter["real_server"];
    let r = project(case, case, &case["cli_exit_code"]);
    assert_eq!((r.totals.replies, r.totals.errors), (7, 2));
    let mut projected = 1;
    for source in CASES {
        assert!(diagnose(source).is_err());
        let archive = fixture(source);
        for case in archive["cases"].as_array().unwrap() {
            let r = project(case, case, &case["cli_exit_code"]);
            projected += 1;
            assert_eq!(json!(r.incomplete), case["incomplete"]);
            match case["case"].as_str().unwrap() {
                "quiet-counters" => assert_eq!((r.totals.quiet_errors, r.totals.replies), (2, 6)),
                "quiet-concat" => assert_eq!(r.totals.quiet_errors, 4),
                "quiet-mutations" => assert_eq!((r.totals.quiet_errors, r.totals.replies), (4, 9)),
                "stat-series" => assert_eq!((r.totals.stat_entries, r.totals.replies), (172, 8)),
                "control-stat-at-limit" => assert_eq!(r.totals.stat_entries, 4096),
                "quitq-only" => assert_eq!(r.assessment, Assessment::NoObservations),
                "version" => assert_eq!(r.observations[0].replies[0].reply.result, "ok"),
                _ => {}
            }
        }
    }
    assert_eq!(projected, 42);
}

#[test]
fn independent_client_order_and_verified_ids_link_nine_of_fifty_three_requests() {
    let archive = fixture(MUTATIONS);
    let ids = archive["client_oracle"]["verified_response_ids"]
        .as_array()
        .unwrap();
    let replies = archive["cases"][0]["events"].as_array().unwrap();
    assert_eq!(ids.len(), replies.len());
    // Recreate only operation tags from memcached_wire::quiet_mutations.
    let commands = ["setq", "replaceq", "deleteq", "addq"]
        .into_iter()
        .cycle()
        .take(40)
        .chain([
            "setq", "addq", "get", "addq", "replaceq", "get", "deleteq", "replaceq", "deleteq",
            "setq", "noop", "get", "get",
        ]);
    let mut events: Vec<_> = commands
        .enumerate()
        .map(|(i, op)| json!({"type":"request","tag":i+1,"operation":op}))
        .collect();
    assert_eq!(
        json!(events.len()),
        archive["client_oracle"]["pipelined_requests"]
    );
    for (id, event) in ids.iter().zip(replies) {
        let mut item = event.clone();
        item.as_object_mut().unwrap().remove("result");
        item["tag"] = id.clone();
        item["type"] = json!("reply");
        events.push(item);
    }
    let r = read(&trace(Value::Array(events)));
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.requests, s.max_consecutive_requests), (53, 53));
    assert_eq!((s.paired_replies, s.quiet_without_reply), (9, 44));
    assert_eq!((r.totals.quiet_errors, r.totals.misses), (4, 1));
    let row = &r.observations[0];
    for (id, view) in ids.iter().zip(&row.replies) {
        assert_eq!(view.request_index, Some(id.as_u64().unwrap() as usize - 1));
    }
    let mut quiet = row
        .exchange
        .as_ref()
        .unwrap()
        .requests
        .iter()
        .filter(|r| r.state == State::QuietWithoutReply);
    assert!(quiet.all(|r| r.reply_index.is_none() && r.boundary.unwrap().reply_index == 59));
}
