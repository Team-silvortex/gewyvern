use gewyvern::evidence::Assessment;
use gewyvern::evidence::memcached::{InputError, MAX_REPORT_BYTES, ReplyView, Report, State};

pub(super) const HELP: &str = "gewyvern evidence memcached --report REPORT.json [--json]
  Read a capture-memcached v1 binary reply report or a separate ordered
  memcached_binary_exchange_trace v1 file with sanitized client tags.
  Only the trace can show request pipelines or pair requests with replies.
  Silence is not proof of a successful write or a cache miss.
  No capture, cache connection, runtime configuration or state writes.
  Exit 0: observed, including errors; 3: gaps or no observations; 2: input error.";

pub(super) fn explain(err: InputError) -> String {
    match err {
            InputError::TooLarge => format!("Memcached report exceeds {MAX_REPORT_BYTES} bytes"),
            InputError::InvalidReport => "expected a capture-memcached v1 report or a memcached_binary_exchange_trace v1 tag sequence".into(),
            InputError::InvalidConnection(i) => format!("inconsistent Memcached observations at connections[{i}]"),
            InputError::InvalidEvent(i, j) => format!("inconsistent Memcached event at connections[{i}].events[{j}]"),
            InputError::InconsistentCoverage => "inconsistent Memcached coverage: check incomplete, counters and connection outcomes".into(),
        }
}

fn reply(i: usize, view: &ReplyView) {
    let r = view.reply;
    let request = view
        .request_index
        .map_or_else(String::new, |j| format!(" request@{j}"));
    let detail = match (r.key_bytes, r.value_bytes, r.entries) {
        (Some(k), Some(v), _) => format!(" key bytes {k}, value bytes {v}"),
        (_, Some(v), _) => format!(" value bytes {v}"),
        (_, _, Some(n)) => format!(" entries {n}"),
        _ => String::new(),
    };
    let next = view
        .next_success_index
        .map_or_else(String::new, |j| format!("; later status 0 at @{j}"));
    println!(
        "  connections[{i}].events[{}] {}: {} (status {}){request}{detail}{next}",
        view.event_index,
        r.operation.name(),
        r.result,
        r.status,
    );
}

fn trace_examples(report: &Report) {
    let rows = report
        .observations
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.exchange.as_ref().map(|e| (i, e)));
    for (i, p) in rows
        .clone()
        .flat_map(|(i, e)| e.pipelines.iter().map(move |p| (i, p)))
        .take(3)
    {
        println!(
            "  connections[{i}].events[{}]: {} consecutive requests",
            p.first_request_index, p.requests
        );
    }
    for (i, j, problem) in rows
        .clone()
        .flat_map(|(i, e)| {
            e.unmatched_reply_indexes
                .iter()
                .map(move |j| (i, j, "unmatched"))
                .chain(
                    e.ambiguous_reply_indexes
                        .iter()
                        .map(move |j| (i, j, "ambiguous")),
                )
        })
        .take(4)
    {
        println!("  connections[{i}].events[{j}]: {problem} reply");
    }
    let requests = rows.flat_map(|(i, e)| e.requests.iter().map(move |r| (i, r)));
    for (i, r) in requests
        .clone()
        .filter(|(_, r)| matches!(r.state, State::Pending | State::Ambiguous))
        .take(4)
    {
        println!(
            "  connections[{i}].events[{}] {}: {:?} request",
            r.request_index,
            r.operation.name(),
            r.state
        );
    }
    for (i, r) in requests
        .filter(|(_, r)| r.state == State::QuietWithoutReply)
        .take(4)
    {
        if let Some(boundary) = r.boundary {
            println!(
                "  connections[{i}].events[{}] {}: no reply observed; {} reply @{}",
                r.request_index,
                r.operation.name(),
                boundary.operation.name().to_ascii_uppercase(),
                boundary.reply_index
            );
        }
    }
}

pub(super) fn render(report: &Report) {
    let label = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps => "gaps; check coverage and unresolved requests or replies",
        Assessment::NoObservations => "no replies observed",
    };
    let t = &report.totals;
    println!("Memcached binary evidence: {label}");
    println!(
        "  Connections: {}; replies: {}; hits: {} ({} empty); misses: {}; STAT entries: {}",
        report.connections, t.replies, t.hits, t.empty_hits, t.misses, t.stat_entries
    );
    println!(
        "  Errors: {} ({} with later status 0); quiet replies: {}, including {} errors",
        t.errors, t.errors_with_later_success, t.quiet_replies, t.quiet_errors
    );
    if let Some(s) = &report.exchange_summary {
        println!(
            "  Ordered trace: {} requests; paired replies: {}; pipelined connections: {}; longest request run: {}",
            s.requests,
            s.paired_replies,
            s.pipelined_connection_indexes.len(),
            s.max_consecutive_requests
        );
        println!(
            "  Quiet requests: {}; without reply before a matched boundary: {}; pending: {}; ambiguous requests: {}",
            s.quiet_requests, s.quiet_without_reply, s.pending_requests, s.ambiguous_requests
        );
        println!(
            "  Unmatched replies: {}; ambiguous replies: {}",
            s.unmatched_replies, s.ambiguous_replies
        );
        trace_examples(report);
    } else {
        let peak = report
            .observations
            .iter()
            .filter(|o| o.outcome == "framed")
            .filter_map(|o| o.max_replies_per_segment)
            .max();
        if let Some(peak) = peak {
            println!(
                "  Framed sockets: peak {peak} wire frames per segment (STAT can span many frames)."
            );
        }
        println!("  Replies only: request count, pipeline and request associations are unknown.");
        for &i in report.gap_connection_indexes.iter().take(4) {
            println!(
                "  connections[{i}]: {} (gap)",
                report.observations[i].outcome
            );
        }
        if let Some(c) = &report.counters
            && report.incomplete == Some(true)
        {
            println!(
                "  TCP: {} unanchored, {} missing cookie, {} admission failures, {} invalid packets",
                c.unanchored_payload_packets,
                c.missing_cookie,
                c.admission_failures,
                c.invalid_packets
            );
        }
    }
    let replies = report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, o)| o.replies.iter().map(move |v| (i, v)));
    for (i, v) in replies
        .clone()
        .filter(|(_, v)| v.reply.is_error())
        .take(6)
        .chain(replies.filter(|(_, v)| !v.reply.is_error()).take(4))
    {
        reply(i, v);
    }
    println!(
        "  Silence proves neither a write nor a miss. Later replies do not prove retries. Use --json for all indexes."
    );
}
