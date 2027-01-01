use gewyvern::evidence::Assessment;
use gewyvern::evidence::http::{InputError, MAX_REPORT_BYTES, Report, Source};
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::Duration;

const GAP_LIMIT: usize = 4;

pub(super) const HELP: &str =
    "gewyvern evidence http --report REPORT.json [--client-completed N] [--json | --review-json]
  Read one saved capture-http-status JSON report. HTTP/1.1 only.
  Detect first status prefix, response sequence or request timing (including rolling).
  Recompute durations and percentiles from retained completed requests only.
  --client-completed N: compare a client count for the same timing window,
  including retired completions. A difference is not a loss count.
  No capture, HTTP requests, runtime configuration or state writes.
  Exit 0: observed, including 4xx/5xx; 3: gaps, count mismatch or no observations; 2: input error.";

pub(super) fn explain(err: InputError) -> String {
    match err {
        InputError::TooLarge => format!("HTTP report exceeds {MAX_REPORT_BYTES} bytes"),
        InputError::InvalidReport => {
            "expected a capture-http-status v1 JSON report with HTTP/1.1 connection observations".into()
        }
        InputError::InvalidConnection(i) => {
            format!("inconsistent HTTP/1.1 observations at connections[{i}]")
        }
        InputError::InconsistentCoverage => {
            "inconsistent HTTP/1.1 coverage: check map capacity, incomplete, counters and connection outcomes".into()
        }
        InputError::TimingRequired => {
            "--client-completed requires an HTTP/1.1 request timing report".into()
        }
    }
}

fn duration(ns: &Value) -> String {
    match ns.as_u64() {
        Some(n) => format!("{:?}", Duration::from_nanos(n)),
        None => "unavailable".into(),
    }
}

fn timings(summary: &Value, report: &Report) {
    let coverage = &summary["coverage"];
    println!(
        "  Connections with completed samples: {} of {}",
        coverage["connections_with_samples"], coverage["reported_connections"]
    );
    println!(
        "  Retained requests: {} completed, {} pending; unfinished uploads: {}",
        summary["completed_requests"], summary["pending_requests"], summary["unfinished_uploads"]
    );
    if let Some(rolling) = summary.get("rolling_window") {
        println!(
            "  Rolling: {} observed completions, including {} retired. Latency uses retained samples only.",
            rolling["observed_completed_requests"], rolling["retired_completed_requests"]
        );
    }
    if let Some(check) = &report.completion_check {
        super::comparison(check, "completed HTTP/1.1 pairs including retired samples");
    }
    let total = &summary["metrics"]["total_ns"];
    let slow = &total["slowest"];
    if slow.is_null() {
        println!("  No completed request timings in this window.");
        return;
    }
    println!(
        "  Request time (n={}, excludes reuse idle): P50 {} / P95 {} / P99 {}",
        total["samples"],
        duration(&total["p50_ns"]),
        duration(&total["p95_ns"]),
        duration(&total["p99_ns"])
    );
    println!(
        "  Slowest: {} {} in {} at connections[{}].transactions[{}] (socket index {})",
        slow["method"].as_str().unwrap_or_default(),
        slow["status"],
        duration(&slow["duration_ns"]),
        slow["connection_index"],
        slow["transaction_index"],
        slow["socket_transaction_index"]
    );
    let inference = &summary["phase_attribution"]["inference"];
    if let Some(phase) = inference["p95_tail_phase"].as_str() {
        println!(
            "  P95 tail inference: {phase} accounts for more than half the observed time; not a root cause."
        );
    }
}

fn pending(row: &Value) -> usize {
    row["transactions"].as_array().map_or(0, |requests| {
        requests.iter().filter(|tx| tx["status"].is_null()).count()
    })
}

fn gap_examples(report: &Report) -> BTreeSet<usize> {
    let gaps = &report.gap_connection_indexes;
    let mut selected = BTreeSet::new();
    if gaps.len() > GAP_LIMIT && report.source_kind == Source::Timing {
        // Reserve distinct clues before filling in source order. A row
        // may cover several clues; it still occupies only one slot.
        let first = |matches: fn(&Value) -> bool| {
            gaps.iter()
                .copied()
                .find(|&i| matches(&report.observations[i]))
        };
        selected.extend(
            [
                report.withheld_connection_indexes.first().copied(),
                first(|row| row.get("sequence_context").is_some()),
                first(|row| pending(row) > 0),
                first(|row| row.get("upload_progress").is_some()),
            ]
            .into_iter()
            .flatten(),
        );
    }
    for &i in gaps {
        if selected.len() == GAP_LIMIT {
            break;
        }
        selected.insert(i);
    }
    selected
}

fn show_gap(index: usize, row: &Value) {
    println!(
        "  Gap at connections[{index}]: {}",
        row["outcome"].as_str().unwrap_or_default()
    );
    let count = pending(row);
    if count > 0 {
        println!("    Pending requests: {count} without a complete final response.");
    }
    if let Some(context) = row.get("sequence_context") {
        for (side, label) in [("client", "Request"), ("server", "Response")] {
            if let Some(delta) = context.get(side) {
                println!(
                    "    {label} sequence: offset {} bytes from expected; {} payload bytes.",
                    delta["delta_from_expected"], delta["payload_octets"]
                );
            }
        }
        println!("    Offsets alone do not establish packet loss or retransmission.");
    }
    if let Some(signal) = row["pending_signal"].as_str() {
        println!("    Signal: {signal}");
    }
    if let Some(open) = row.get("open_state") {
        println!("    Open phases: {}", open["phases"]);
        if let Some(quiet) = open.get("quiet_ns") {
            println!(
                "    Connection quiet for {} at capture stop.",
                duration(quiet)
            );
        }
    }
    for (name, label) in [("upload_progress", "Upload"), ("body_progress", "Response")] {
        if let Some(progress) = row.get(name) {
            let remaining = if let Some(bytes) = progress.get("remaining_bytes") {
                format!(", {bytes} bytes remaining")
            } else if let Some(bytes) = progress.get("chunk_remaining_bytes") {
                format!(", {bytes} bytes remaining in the current chunk only")
            } else {
                String::new()
            };
            println!(
                "    {label}: {} / {}, {} bytes observed{remaining}",
                progress["framing"].as_str().unwrap_or_default(),
                progress["phase"].as_str().unwrap_or_default(),
                progress["observed_bytes"]
            );
        }
    }
}

pub(super) fn render(report: &Report) {
    let mismatch = report
        .completion_check
        .as_ref()
        .is_some_and(|c| c.absolute_difference != 0);
    let label = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps if report.incomplete => "gaps; inspect counters and connection outcomes",
        Assessment::Gaps if mismatch => "gaps; client and observed completion counts differ",
        Assessment::Gaps => "gaps; inspect the saved summary",
        Assessment::NoObservations => "no HTTP/1.1 statuses observed",
    };
    println!("HTTP/1.1 evidence: {label}");
    println!(
        "  Connections: {}; outcomes: {:?}",
        report.connections, report.by_outcome
    );
    if report.source_kind == Source::Prefix {
        println!(
            "  Verified status prefixes: {} (not complete responses); codes: {:?}",
            report.verified_prefixes, report.by_status
        );
    } else {
        println!(
            "  Responses: {} interim, {} final; codes: {:?}",
            report.interim_responses, report.final_responses, report.by_status
        );
    }
    if let Some(summary) = &report.timing_summary {
        timings(summary, report);
    } else {
        println!("  This mode does not pair requests or measure their latency.");
    }
    render_coverage(report);
}

pub(super) fn render_coverage(report: &Report) {
    if !report.withheld_connection_indexes.is_empty() {
        println!(
            "  Connections with pairing withheld: {}. Request counts on these connections are unknown, not pending.",
            report.withheld_connection_indexes.len()
        );
    }
    if let Some(check) = &report.summary_check {
        if check.differing_fields.is_empty() {
            println!(
                "  Saved summary: {} checked fields match.",
                check.checked_fields.len()
            );
        } else {
            println!(
                "  Saved summary mismatch: {}. Using observed records instead.",
                check.differing_fields.join(", ")
            );
        }
    }
    if report.incomplete {
        super::preview::capture_incomplete(
            &report.counters,
            !report.gap_connection_indexes.is_empty(),
        );
        for index in gap_examples(report) {
            show_gap(index, &report.observations[index]);
        }
        if report.gap_connection_indexes.len() > GAP_LIMIT {
            println!(
                "  Use --json for all {} connection gaps.",
                report.gap_connection_indexes.len()
            );
        }
        println!("  These gaps do not prove a timeout or cancellation.");
    }
}
