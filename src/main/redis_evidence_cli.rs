use super::{Assessment, MachineError, emit, input, read_file, report_args};
use gewyvern::evidence::redis::{
    InputError, MAX_REPORT_BYTES, Report, Timing, TimingSummary, diagnose,
};

pub(super) const HELP: &str = "gewyvern evidence redis --report REPORT.json [--json]
  Read one saved capture-redis-resp v1 report (reply frames or request timing).
  Count RESP2 frames, error locations and bulk lengths, never keys or values.
  Associate only measured serial requests. A reply batch does not prove pipelining.
  No capture, Redis connection, runtime configuration or state writes.
  Exit 0: observed, including errors; 3: gaps or no observations; 2: input error.";

pub(super) fn run(args: &[String]) -> Result<i32, MachineError> {
    let Some((path, json)) = report_args(args, "evidence_redis_options_invalid", HELP)? else {
        return Ok(0);
    };
    let raw = read_file(
        path,
        MAX_REPORT_BYTES,
        "Redis report",
        "evidence_redis_read_failed",
    )?;
    let report = diagnose(&raw).map_err(|why| {
        let message = match why {
            InputError::TooLarge => format!("Redis report exceeds {MAX_REPORT_BYTES} bytes"),
            InputError::InvalidReport => "expected a capture-redis-resp v1 JSON report with bounded RESP2 observations".into(),
            InputError::InvalidConnection(i) => format!("inconsistent RESP2 observations at connections[{i}]"),
            InputError::InvalidTiming(i) => format!("inconsistent RESP2 request association at connections[{i}]"),
            InputError::InconsistentCoverage => "inconsistent RESP2 coverage: check map capacity, incomplete, counters and connection outcomes".into(),
        };
        input("evidence_redis_report_invalid", message)
    })?;
    emit(
        &report,
        &report.assessment,
        json,
        "evidence_redis_encode_failed",
        render,
    )
}

fn timings(report: &Report, summary: &TimingSummary) {
    let dist = &summary.elapsed_ns;
    println!(
        "  Serial associations: {} ({} error replies) on {} connections; {} uncorrelated replies.",
        dist.samples,
        dist.error_replies,
        summary.measured_connections,
        summary.uncorrelated_replies
    );
    if let (Some(p50), Some(p95), Some(p99), Some(slow)) =
        (dist.p50_ns, dist.p95_ns, dist.p99_ns, &dist.slowest)
    {
        println!("  Observed ns: P50 {p50} / P95 {p95} / P99 {p99}");
        println!(
            "  Slowest: {} {} ns at connections[{}].replies[{}]",
            slow.request.command, slow.request.elapsed_ns, slow.connection_index, slow.reply_index
        );
    }
    for (command, group) in &summary.by_command {
        if let (Some(p50), Some(p95), Some(p99)) = (group.p50_ns, group.p95_ns, group.p99_ns) {
            println!(
                "  {command}: samples={}, errors={}; ns P50 {p50} / P95 {p95} / P99 {p99}",
                group.samples, group.error_replies
            );
        }
    }
    for &i in summary.unavailable_connection_indexes.iter().take(4) {
        if let Some(Timing::Unavailable { reason }) = &report.observations[i].timing {
            println!("  connections[{i}]: timing unavailable ({reason})");
        }
    }
    if !summary.unavailable_by_reason.is_empty() {
        println!(
            "  Timing unavailable by reason: {:?}",
            summary.unavailable_by_reason
        );
    }
}

fn render(report: &Report) {
    let label = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps if !report.incomplete => "gaps; saved arrays lack error counts",
        Assessment::Gaps => "gaps; inspect counters and connection outcomes",
        Assessment::NoObservations => "no replies observed",
    };
    let counts = &report.replies;
    println!("Redis RESP2 evidence: {label}");
    println!(
        "  Connections: {}; outcomes: {:?}",
        report.connections, report.by_outcome
    );
    println!(
        "  Top-level frames: {}; simple strings: {}; integers: {}; errors: {}",
        counts.top_level, counts.simple_strings, counts.integers, counts.errors
    );
    println!(
        "  Bulk strings: {} ({} bytes, {} zero-byte); null bulk: {}",
        counts.bulk_strings, counts.bulk_bytes, counts.zero_byte_bulk, counts.null_bulk
    );
    println!(
        "  Arrays: {} ({} empty); null arrays: {}; error frames inside arrays: {}",
        counts.arrays,
        counts.empty_arrays,
        counts.null_arrays,
        counts.array_error_frames.map_or_else(
            || format!(
                "unknown ({} arrays lack counts)",
                counts.arrays_without_error_count
            ),
            |n| n.to_string()
        )
    );
    for e in report.error_examples.iter().take(4) {
        let reply = &report.observations[e.connection_index].replies[e.reply_index];
        let association = match &reply.request {
            Some(req) => format!("{} {} ns", req.command, req.elapsed_ns),
            None => "request uncorrelated".into(),
        };
        println!(
            "  connections[{}].replies[{}]: {} errors={}; {association}",
            e.connection_index, e.reply_index, e.location, e.error_frames
        );
    }
    println!(
        "  Max replies per segment: {}; connections with batches: {}. Batching does not prove pipelining.",
        report.max_replies_per_segment,
        report.batched_connection_indexes.len()
    );
    if let Some(summary) = &report.timing_summary {
        timings(report, summary);
    } else {
        println!("  Reply frames alone do not identify commands or measure request latency.");
    }
    if report.incomplete {
        let c = &report.counters;
        println!(
            "  TCP: {} unanchored, {} missing cookie, {} admission failures, {} invalid packets",
            c.unanchored_payload_packets, c.missing_cookie, c.admission_failures, c.invalid_packets
        );
        for &i in report.gap_connection_indexes.iter().take(4) {
            println!("  connections[{i}]: {}", report.observations[i].outcome);
        }
        println!("  Missing evidence does not prove a timeout.");
    }
    println!("  Use --json for ordered replies, associations and per-connection details.");
}
