use super::{Assessment, MachineError, emit, input, read_file};
use gewyvern::evidence::http::{InputError, MAX_REPORT_BYTES, Report, Source, diagnose};
use serde_json::Value;

pub(super) const HELP: &str = "gewyvern evidence http --report REPORT.json [--json]
  Read one saved capture-http-status JSON report. HTTP/1.1 only.
  Detect first status prefix, response sequence or request timing (including rolling).
  Recompute durations and percentiles from retained completed requests only.
  No capture, HTTP requests, runtime configuration or state writes.
  Exit 0: observed, including 4xx/5xx; 3: gaps or no observations; 2: input error.";

pub(super) fn run(args: &[String]) -> Result<i32, MachineError> {
    let Some((path, json)) = super::report_args(args, "evidence_http_options_invalid", HELP)?
    else {
        return Ok(0);
    };
    let raw = read_file(
        path,
        MAX_REPORT_BYTES,
        "HTTP report",
        "evidence_http_read_failed",
    )?;
    let report = diagnose(&raw).map_err(|why| {
        let message = match why {
            InputError::TooLarge => format!("HTTP report exceeds {MAX_REPORT_BYTES} bytes"),
            InputError::InvalidReport => "expected a capture-http-status v1 JSON report with HTTP/1.1 connection observations".into(),
            InputError::InvalidConnection(i) => format!("inconsistent HTTP/1.1 observations at connections[{i}]"),
            InputError::InconsistentCoverage => "inconsistent HTTP/1.1 coverage: check map capacity, incomplete, counters and connection outcomes".into(),
        };
        input("evidence_http_report_invalid", message)
    })?;
    emit(
        &report,
        &report.assessment,
        json,
        "evidence_http_encode_failed",
        render,
    )
}

fn timings(summary: &Value) {
    let coverage = &summary["coverage"];
    println!(
        "  Connections with completed samples: {} of {}",
        coverage["connections_with_samples"], coverage["reported_connections"]
    );
    println!(
        "  Requests: {} completed, {} pending; unfinished uploads: {}",
        summary["completed_requests"], summary["pending_requests"], summary["unfinished_uploads"]
    );
    if let Some(rolling) = summary.get("rolling_window") {
        println!(
            "  Rolling: retained samples only; {} retired completions not timed here.",
            rolling["retired_completed_requests"]
        );
    }
    let total = &summary["metrics"]["total_ns"];
    let slow = &total["slowest"];
    if slow.is_null() {
        println!("  No completed request timings in this window.");
        return;
    }
    println!(
        "  Observed total ns (excludes reuse idle): P50 {} / P95 {} / P99 {}",
        total["p50_ns"], total["p95_ns"], total["p99_ns"]
    );
    println!(
        "  Slowest: {} {} in {} ns at connections[{}].transactions[{}] (socket index {})",
        slow["method"].as_str().unwrap_or_default(),
        slow["status"],
        slow["duration_ns"],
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

fn show_gap(index: usize, row: &Value) {
    println!(
        "  Gap at connections[{index}]: {}",
        row["outcome"].as_str().unwrap_or_default()
    );
    if let Some(signal) = row["pending_signal"].as_str() {
        println!("    Signal: {signal}");
    }
    if let Some(open) = row.get("open_state") {
        println!("    Open phases: {}", open["phases"]);
        if let Some(quiet) = open.get("quiet_ns") {
            println!("    Connection quiet for {quiet} ns at capture stop.");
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

fn render(report: &Report) {
    let label = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps if !report.incomplete => "gaps; inspect the saved summary",
        Assessment::Gaps => "gaps; inspect counters and connection outcomes",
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
        timings(summary);
        if let Some(check) = &report.summary_check {
            if check.differing_fields.is_empty() {
                println!(
                    "  Saved summary: {} checked fields match.",
                    check.checked_fields.len()
                );
            } else {
                println!(
                    "  Saved summary mismatch: {}. Using retained records instead.",
                    check.differing_fields.join(", ")
                );
            }
        }
    } else {
        println!("  This mode does not pair requests or measure their latency.");
    }
    if report.incomplete {
        let c = &report.counters;
        println!(
            "  TCP: {} unanchored, {} missing cookie, {} admission failures, {} invalid packets",
            c.unanchored_payload_packets, c.missing_cookie, c.admission_failures, c.invalid_packets
        );
        for &index in report.gap_connection_indexes.iter().take(4) {
            show_gap(index, &report.observations[index]);
        }
        if report.gap_connection_indexes.len() > 4 {
            println!(
                "  Use --json for all {} connection gaps.",
                report.gap_connection_indexes.len()
            );
        }
        println!("  These gaps do not prove a timeout or cancellation.");
    }
}
