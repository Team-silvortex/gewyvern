use super::{MachineError, emit, input, read_file};
use gewyvern::evidence::dns::{
    self, Assessment, GapExample, GapReason, Gaps, InputError, Messages, Report,
};

pub(super) const HELP: &str =
    "gewyvern evidence dns [--udp EXPORT.json [--status STATUS.json]] [--tcp REPORT.json] [--json]
  Read a saved UDP/53 capture export or capture-dns-tcp report, or both.
  No live capture, DNS queries, runtime configuration or state writes.
  UDP: unique question matches and observed intervals. TCP: candidates only.
  --status compares UDP metadata only, not liveness or window identity.
  Never proves resolution, timeout or retry. No names or payloads in output.
  Exit 0: observed pairs; 3: gaps or no observations; 2: input error.";

fn read(path: Option<&str>, limit: u64, source: &str) -> Result<Option<String>, MachineError> {
    path.map(|p| read_file(p, limit, source, "evidence_dns_read_failed"))
        .transpose()
}

pub(super) fn run(rest: &[String]) -> Result<i32, MachineError> {
    let invalid = || input("evidence_dns_options_invalid", HELP);
    let mut args = rest.iter().map(String::as_str);
    let (mut udp, mut tcp, mut status, mut json) = (None, None, None, false);
    while let Some(arg) = args.next() {
        let slot = match arg {
            "--udp" if udp.is_none() => &mut udp,
            "--tcp" if tcp.is_none() => &mut tcp,
            "--status" if status.is_none() => &mut status,
            "--json" if !json => {
                json = true;
                continue;
            }
            _ => return Err(invalid()),
        };
        *slot = Some(
            args.next()
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
                .ok_or_else(invalid)?,
        );
    }
    if udp.is_none() && (status.is_some() || tcp.is_none()) {
        return Err(invalid());
    }
    let udp = read(udp, dns::MAX_UDP_BYTES, "UDP export")?;
    let tcp = read(tcp, dns::MAX_TCP_BYTES, "TCP report")?;
    let status = read(status, dns::MAX_STATUS_BYTES, "UDP status")?;
    let report = dns::diagnose_with_status(udp.as_deref(), tcp.as_deref(), status.as_deref()).map_err(|error| match error {
        InputError::NoInput => invalid(),
        InputError::InvalidUdp => input("evidence_dns_udp_invalid", "expected a UDP/53 capture export with consistent counters and packet facts, not status.json"),
        InputError::InvalidTcp => input("evidence_dns_tcp_invalid", "expected a consistent capture-dns-tcp report (dns_tcp_frames v1)"),
        InputError::InvalidStatus => input("evidence_dns_status_invalid", "expected a UDP status.json with consistent capture metadata"),
    })?;
    emit(
        &report,
        &report.assessment,
        json,
        "evidence_dns_encode_failed",
        render,
    )
}

fn details(messages: &Messages, gaps: &Gaps) {
    let mut rcodes = Vec::new();
    for (&code, count) in &messages.header_rcode_counts {
        let name = match code {
            0 => "NOERROR",
            1 => "FORMERR",
            2 => "SERVFAIL",
            3 => "NXDOMAIN",
            4 => "NOTIMP",
            5 => "REFUSED",
            _ => "RCODE",
        };
        rcodes.push(format!("{name}({code})={count}"));
    }
    println!(
        "  Queries: {}, responses: {}, truncated: {}; header RCODE counts: {}",
        messages.queries,
        messages.responses,
        messages.truncated_responses,
        if rcodes.is_empty() {
            "none".into()
        } else {
            rcodes.join(", ")
        }
    );
    println!(
        "  ID groups: query only {}, response only {}, ambiguous {}, question mismatch {}",
        gaps.query_only, gaps.response_only, gaps.ambiguous_id, gaps.question_mismatch
    );
}

fn show_gap<L: std::fmt::Display>(gap: &GapExample<L>) {
    let why = match gap.reason {
        GapReason::QueryOnly => "query without reply",
        GapReason::ResponseOnly => "reply without query",
        GapReason::AmbiguousId => "repeated ID",
        GapReason::QuestionMismatch => "question mismatch",
        GapReason::ReversedPair => "reply precedes query",
    };
    let source = gap.connection_index.map_or_else(
        || "fact IDs".to_string(),
        |i| format!("connection {i}, frame indexes"),
    );
    let locations = [
        ("query", &gap.query),
        ("response", &gap.response),
        ("repeat query", &gap.repeated_query),
        ("repeat response", &gap.repeated_response),
    ]
    .into_iter()
    .filter_map(|(label, pos)| pos.as_ref().map(|n| format!("{label} {n}")))
    .collect::<Vec<_>>()
    .join(", ");
    println!(
        "  Gap: {why}, message {} ({source}: {locations})",
        gap.message_id
    );
}

fn render(report: &Report) {
    println!(
        "DNS evidence: {}",
        match report.assessment {
            Assessment::Observed => "paired observations",
            Assessment::Gaps => "gaps; inspect capture state and unmatched observations",
            Assessment::NoObservations => "no paired observations in the supplied windows",
        }
    );
    if let Some(u) = &report.udp {
        let c = &u.capture;
        println!(
            "UDP: matched pairs {}, accepted facts {}, rejected {}, unsupported {}, reversed {}",
            u.matched_pairs,
            u.window_facts,
            u.window_rejected,
            u.unsupported_messages,
            u.reversed_pairs
        );
        println!(
            "  Run {}: {:?}, final_accounted={}, incomplete={}",
            c.run_id, c.state, c.final_accounted, c.incomplete
        );
        println!(
            "  Run totals: received {}, retained {}, ring drops {}, userspace drops {}, decode rejects {}",
            c.received, c.retained, c.kernel.ring_dropped, c.userspace_dropped, c.decode_rejected
        );
        if c.incomplete {
            println!(
                "  Kernel: {} unsupported, {} malformed, {} missing cookie",
                c.kernel.unsupported, c.kernel.malformed, c.kernel.no_cookie
            );
        }
        if u.window_exceeds_retained {
            println!(
                "  Failed capture: window exceeds last unconfirmed counters; do not add them together."
            );
        }
        if u.analysis_degraded {
            println!(
                "  Export analysis marked degraded; this alone does not establish packet loss."
            );
        }
        if let Some(check) = &report.status_check {
            if check.same_metadata {
                println!(
                    "  Status metadata matches; window identity and liveness are not established."
                );
            } else {
                println!(
                    "  Status mismatch (run {}, {:?}): {}. Check both files before attributing this window.",
                    check.status.run_id,
                    check.status.state,
                    check.differing_fields.join(", ")
                );
            }
        }
        details(&u.messages, &u.gaps);
        if u.outside_client_scope != 0 || u.noerror_zero_answers != 0 {
            println!(
                "  {} outside client scope; {} non-truncated NOERROR with zero answers",
                u.outside_client_scope, u.noerror_zero_answers
            );
        }
        if let Some(id) = u.unsupported_fact_ids.first() {
            println!("  Incomplete or unsupported DNS question: inspect fact {id}.");
        }
        if let Some(gap) = u.gap_examples.first() {
            show_gap(gap);
        }
        if let (Some(t), Some(pair)) = (&u.elapsed_ms, u.examples.first()) {
            println!(
                "  Observed ms: P50 {} / P95 {} / P99 {}; slowest {} ms (facts {} -> {})",
                t.p50, t.p95, t.p99, pair.elapsed_ms, pair.query_fact_id, pair.response_fact_id
            );
        }
        if u.pairs_with_aggregate_time != 0 {
            println!(
                "  {} pairs use aggregate observation times, not individual wire timestamps.",
                u.pairs_with_aggregate_time
            );
        }
    }
    if let Some(t) = &report.tcp {
        println!(
            "TCP: candidate pairs {}, connections {}, incomplete={}",
            t.candidate_pairs, t.connections, t.incomplete
        );
        details(&t.messages, &t.gaps);
        if t.incomplete {
            let c = &t.counters;
            println!(
                "  TCP: {} unanchored, {} missing cookie, {} admission failures, {} invalid packets",
                c.unanchored_payload_packets,
                c.missing_cookie,
                c.admission_failures,
                c.invalid_packets
            );
        }
        if let Some(gap) = t.gap_examples.first() {
            show_gap(gap);
        }
        println!(
            "  Direction outcomes: queries {:?}, responses {:?}",
            t.query_outcomes, t.response_outcomes
        );
    }
    println!("These observations do not prove resolution, timeout or a TCP retry.");
}
