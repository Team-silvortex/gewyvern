use gewyvern::evidence::kafka::{
    BatchAckCheck, BatchAckReport, InputError, Issue, MAX_REPORT_BYTES, Outcome, PartitionOutcome,
    Report, Request, RetryIssue,
};

pub(super) const HELP: &str = "gewyvern evidence kafka --report REPORT.json [--client-completed N] [--client-acknowledged-batches N] [--json | --review-json]
  Read one redacted kafka_produce_exchange_trace v1. Match responses by
  connection and correlation ID, then by topic index and partition.
  Separate acks=0, leader and all-ISR acknowledgements, partial success,
  partition errors and explicit batch retries. No topic names or records.
  --client-completed N: Produce attempts with exact partition replies, including errors.
  --client-acknowledged-batches N: logical batches with a positive ack, once
  across linked retries. Use either or both. A difference is not a loss count.
  No network, capture, broker, retries or runtime state writes.
  Exit 0: observed, including broker errors; 3: gaps or no requests; 2: input error.";

pub(super) fn explain(err: InputError) -> String {
    match err {
        InputError::TooLarge => format!("Kafka report exceeds {MAX_REPORT_BYTES} bytes"),
        InputError::InvalidEvent(i, j) => format!(
            "check acks, unique topic partitions and counts at connections[{i}].events[{j}]"
        ),
        _ => {
            "expected a redacted kafka_produce_exchange_trace v1 with ordered Produce events".into()
        }
    }
}

fn issue(i: Issue) -> &'static str {
    match i {
        Issue::NoRequest => "no matching request",
        Issue::RepeatedResponse => "repeated response",
        Issue::NoAckExpected => "unexpected reply for acks=0",
        Issue::AmbiguousCorrelation => "ambiguous correlation ID",
        Issue::UnmatchedTimeout => "no matching pending request for timeout",
        Issue::OutOfOrder => "response order gap",
    }
}

fn retry_reason(issue: RetryIssue) -> &'static str {
    match issue {
        RetryIssue::NotEarlier => "reference is not earlier",
        RetryIssue::NoRequest => "no request at reference",
        RetryIssue::NoPartition => "no matching partition",
        RetryIssue::ChangedCount => "changed record count",
        RetryIssue::UnresolvedParent => "unresolved earlier attempt",
        RetryIssue::NotLatestAttempt => "reference skips a later attempt",
    }
}

fn example(i: usize, r: &Request) {
    let result = match r.outcome {
        Outcome::Acknowledged => "acknowledged",
        Outcome::AllErrors => "all partitions reported errors",
        Outcome::PartialSuccess => "partial success",
        Outcome::NoAckRequired => "no reply expected, delivery unconfirmed",
        Outcome::Pending => "pending",
        Outcome::TimedOut => "client timeout without reply",
        Outcome::Incomplete => "incomplete partition match",
        Outcome::Ambiguous => "ambiguous correlation ID",
    };
    let at = r.request_at;
    let ack = match r.acks {
        0 => "none",
        1 => "leader",
        _ => "all ISR",
    };
    println!(
        "  request[{i}] connections[{}].events[{}] id={} acks={} ({ack}): {result}",
        at.connection_index, at.event_index, r.correlation_id, r.acks
    );
    if let Some(j) = r.timeout_event_index {
        println!("    Client timeout: events[{j}]");
    }
    if let Some(j) = r.response_event_index {
        let late = if r.timeout_event_index.is_some() {
            " after client timeout"
        } else {
            ""
        };
        println!("    Response: events[{j}]{late}");
    }
    // Show errors and gaps before successes, even in a large batch.
    for p in super::preview::varied(&r.partitions, [3, 3], |p| {
        let level = usize::from(
            p.retry_issue.is_none()
                && !matches!(
                    p.outcome,
                    PartitionOutcome::Error | PartitionOutcome::Unknown
                ),
        );
        (level, (p.outcome, p.retry_issue))
    }) {
        let status = match &p.error {
            Some(e) => format!("error {} ({})", e.code, e.name.unwrap_or("unmapped")),
            None if p.outcome == PartitionOutcome::Acknowledged => "acknowledged".into(),
            None if p.outcome == PartitionOutcome::NoAckRequired => "unconfirmed".into(),
            None if r.response_event_index.is_some() && p.response_partition_index.is_none() => {
                "missing from response".into()
            }
            None => "unknown".into(),
        };
        let batch = match (p.batch_index, p.retry_issue) {
            (Some(b), _) => format!("batch[{b}]"),
            (_, Some(reason)) => format!("unlinked retry ({})", retry_reason(reason)),
            _ => "unlinked retry".into(),
        };
        println!(
            "    topic[{}] partition {}: {status}; {batch}, records={}",
            p.topic_index, p.partition, p.record_count
        );
    }
}

pub(super) fn render(report: &Report) {
    render_report(report, None);
}

pub(super) fn observed_secondary(checked: &BatchAckReport) -> u64 {
    checked.batch_ack_check.observed_acknowledged_batches
}

pub(super) fn render_checked(checked: &BatchAckReport) {
    render_report(&checked.report, Some(&checked.batch_ack_check));
}

fn render_report(report: &Report, batches: Option<&BatchAckCheck>) {
    let assessment = super::verdict(&report.assessment, "no requests", "gaps");
    println!(
        "Kafka Produce evidence: {assessment} (connections: {})",
        report.connections
    );
    let Some(s) = &report.exchange_summary else {
        return;
    };
    println!(
        "  Requests: {}; responses: {}; acknowledged: {}; partial success: {}; all errors: {}",
        s.requests.len(),
        report.totals.produce_responses,
        s.acknowledged,
        s.partial_success,
        s.all_errors
    );
    println!(
        "  No ack required: {}; pending: {}; timed out: {}; incomplete: {}; ambiguous: {}",
        s.no_ack_required, s.pending, s.timed_out, s.incomplete, s.ambiguous
    );
    if let Some(check) = &report.completion_check {
        super::comparison(
            check,
            "Produce attempts with exact partition replies, including errors",
        );
    }
    if s.incomplete != 0 || s.timed_out != 0 || s.pending != 0 {
        println!(
            "  An outstanding request, client timeout or partition mismatch does not prove capture loss."
        );
    }
    println!(
        "  Partition attempts: {}; acknowledged: {}; errors: {}; unconfirmed: {}; unknown: {}",
        report.totals.batch_attempts,
        s.acknowledged_partitions,
        s.partition_errors,
        s.unconfirmed_partitions,
        s.unknown_partitions
    );
    println!(
        "  Partition acknowledgements: leader only: {}; all ISR: {}",
        s.leader_acknowledgements, s.all_isr_acknowledgements
    );
    println!(
        "  Linked batches: {}; acknowledged: {}; records in acknowledged batches: {}",
        s.batches.len(),
        s.acknowledged_batches,
        s.acknowledged_records
    );
    if let Some(check) = batches {
        let detail = super::preview::count_detail(&check.relation, check.absolute_difference);
        println!(
            "  Batch comparison: {} client vs {} observed acknowledged batches (once across linked retries); {detail}.",
            check.client_acknowledged_batches, check.observed_acknowledged_batches
        );
    }
    if batches.is_some() || report.completion_check.is_some() {
        println!(
            "  acks=0 needs no reply. A Produce reply can cover several batches; a retry is a new attempt, not a new batch."
        );
    }
    println!(
        "  Retries: {}; only acknowledged on retry: {}; batches with multiple acks: {}; unlinked retries: {}",
        s.retries, s.acknowledged_on_retry, s.multiple_acknowledgements, s.unlinked_retries
    );
    println!(
        "  Client timeouts: {}; late responses: {}; unlinked events: {}; extra partitions: {}; order gaps: {}",
        s.client_timeouts,
        s.late_responses,
        s.unlinked_events,
        s.unexpected_partitions,
        s.out_of_order_responses
    );
    let events = report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, row)| row.events.iter().map(move |e| (i, e)));
    let issues = events
        .clone()
        .filter_map(|(i, e)| Some((i, e.event_index, e.issue?)));
    for (i, j, reason) in super::preview::varied(issues, [4], |&(_, _, why)| (0, why)) {
        println!("  Gap: connections[{i}].events[{j}]: {}", issue(reason));
    }
    let extra = events.flat_map(|(i, e)| {
        e.unexpected_partition_indexes
            .iter()
            .map(move |k| (i, e.event_index, k))
    });
    for (i, j, k) in extra.take(4) {
        println!("  Gap: connections[{i}].events[{j}].partitions[{k}]: unexpected partition");
    }
    // Reserve one place per unresolved outcome, even when earlier attempts
    // combined a broker result with an invalid retry link or a late reply.
    for (i, r) in super::preview::varied(s.requests.iter().enumerate(), [4, 3, 2], |(_, r)| {
        let exceptional =
            r.timeout_event_index.is_some() || r.partitions.iter().any(|p| p.retry_issue.is_some());
        match r.outcome {
            Outcome::Pending | Outcome::TimedOut | Outcome::Incomplete | Outcome::Ambiguous => {
                (0, (r.outcome, false))
            }
            Outcome::Acknowledged | Outcome::NoAckRequired if !exceptional => {
                (2, (r.outcome, false))
            }
            _ => (1, (r.outcome, exceptional)),
        }
    }) {
        example(i, r);
    }
    let retried = s
        .batches
        .iter()
        .enumerate()
        .filter(|(_, b)| b.attempts.len() > 1);
    for (i, batch) in super::preview::varied(retried, [4], |(_, b)| {
        (0, (b.acknowledgements.min(2), b.errors != 0))
    }) {
        let original = batch.attempts[0];
        let last = batch.attempts[batch.attempts.len() - 1];
        println!(
            "  batch[{i}] topic[{}] partition {}: request[{}] to request[{}], attempts={}, acks={}, errors={}",
            batch.topic_index,
            batch.partition,
            original.request_index,
            last.request_index,
            batch.attempts.len(),
            batch.acknowledgements,
            batch.errors
        );
    }
    if s.errors_by_code.contains_key(&20) {
        println!(
            "  Error 20 reports an append with insufficient replicas, not a confirmed rejection."
        );
    }
    println!(
        "  Errors do not count lost records. Acknowledgements do not prove transaction commit or exactly-once delivery. Use --json for all links."
    );
}
