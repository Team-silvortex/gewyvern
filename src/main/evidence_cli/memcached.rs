use gewyvern::evidence::memcached::{ReplyView, Report, State};

pub(super) const HELP: &str =
    "gewyvern evidence memcached --report REPORT.json [--client-completed N] [--json | --review-json]
  Read a capture-memcached v1 binary reply report or a separate ordered
  memcached_binary_exchange_trace v1 file with sanitized client tags.
  Only the trace can show request pipelines or pair requests with replies.
  --client-completed N: ordered trace only. Count paired replies including
  errors, misses and NOOP, not silent commands. A difference is not a loss count.
  Silence is not proof of a successful write or a cache miss.
  No capture, cache connection, runtime configuration or state writes.
  Exit 0: observed, including errors; 3: gaps or no observations; 2: input error.";

pub(super) const EXPECTED: &str =
    "expected a capture-memcached v1 report or a memcached_binary_exchange_trace v1 tag sequence";
pub(super) const EVENT_ERROR: &str = "inconsistent Memcached event";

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
    let problems = rows.clone().flat_map(|(i, e)| {
        e.unmatched_reply_indexes
            .iter()
            .map(move |j| (i, j, "unmatched"))
            .chain(
                e.ambiguous_reply_indexes
                    .iter()
                    .map(move |j| (i, j, "ambiguous")),
            )
    });
    for (i, j, problem) in super::preview::varied(problems, [4], |&(_, _, why)| (0, why)) {
        println!("  connections[{i}].events[{j}]: {problem} reply");
    }
    let requests = rows.flat_map(|(i, e)| e.requests.iter().map(move |r| (i, r)));
    for (i, r) in super::preview::varied(requests, [4, 4], |(_, r)| {
        let level = match r.state {
            State::Pending | State::Ambiguous => 0,
            State::QuietWithoutReply => 1,
            State::Replied => 2,
        };
        (
            level,
            (
                r.state,
                r.operation.quiet(),
                r.boundary.as_ref().map(|b| b.operation),
            ),
        )
    }) {
        if let Some(boundary) = r.boundary {
            println!(
                "  connections[{i}].events[{}] {}: no reply observed; {} reply @{}",
                r.request_index,
                r.operation.name(),
                boundary.operation.name().to_ascii_uppercase(),
                boundary.reply_index
            );
        } else {
            println!(
                "  connections[{i}].events[{}] {}: {:?} request",
                r.request_index,
                r.operation.name(),
                r.state
            );
        }
    }
}

pub(super) fn render(report: &Report) {
    let label = super::verdict(&report.assessment, "no replies observed", "gaps");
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
        if let Some(check) = &report.completion_check {
            super::comparison(
                check,
                "paired Memcached replies including misses and errors",
            );
        }
        if s.quiet_without_reply != 0 || s.pending_requests != 0 {
            println!(
                "  Bounded silence is not a reply. Pending requests have no reply or matching boundary yet."
            );
        }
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
        super::preview::framed_gaps(report);
    }
    let replies = report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, o)| o.replies.iter().map(move |v| (i, v)));
    for (i, v) in super::preview::varied(replies, [6, 4], |(_, v)| {
        (
            usize::from(!v.reply.is_error()),
            (v.reply.operation, v.request_index.is_some(), v.reply.result),
        )
    }) {
        reply(i, v);
    }
    println!(
        "  Silence proves neither a write nor a miss. Later replies do not prove retries. Use --json for all indexes."
    );
}
