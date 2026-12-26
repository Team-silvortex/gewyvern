use gewyvern::evidence::Assessment;
use gewyvern::evidence::kafka::{
    InputError, Issue, MAX_REPORT_BYTES, Outcome, PartitionOutcome, Report, Request,
};

pub(super) const HELP: &str = "gewyvern evidence kafka --report REPORT.json [--json]
  Read one redacted kafka_produce_exchange_trace v1. Match responses by
  connection and correlation ID, then by topic index and partition.
  Separate acks=0, leader and all-ISR acknowledgements, partial success,
  partition errors and explicit batch retries. No topic names or records.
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
    if let Some(j) = r.response_event_index {
        let late = if r.timeout_event_index.is_some() {
            " after client timeout"
        } else {
            ""
        };
        println!("    Response: events[{j}]{late}");
    }
    // Show errors and gaps before successes, even in a large batch.
    for priority in [true, false] {
        for p in r
            .partitions
            .iter()
            .filter(|p| {
                (p.retry_issue.is_some()
                    || matches!(
                        p.outcome,
                        PartitionOutcome::Error | PartitionOutcome::Unknown
                    ))
                    == priority
            })
            .take(3)
        {
            let status = match &p.error {
                Some(e) => format!("error {} ({})", e.code, e.name.unwrap_or("unmapped")),
                None if p.outcome == PartitionOutcome::Acknowledged => "acknowledged".into(),
                None if p.outcome == PartitionOutcome::NoAckRequired => "unconfirmed".into(),
                None => "unknown".into(),
            };
            let batch = p
                .batch_index
                .map_or_else(|| "unlinked retry".into(), |b| format!("batch[{b}]"));
            println!(
                "    topic[{}] partition {}: {status}; {batch}, records={}",
                p.topic_index, p.partition, p.record_count
            );
        }
    }
}

pub(super) fn render(report: &Report) {
    let assessment = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps => "gaps",
        Assessment::NoObservations => "no requests",
    };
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
    for (i, j, reason) in report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, row)| {
            row.events
                .iter()
                .filter_map(move |e| Some((i, e.event_index, e.issue?)))
        })
        .take(4)
    {
        println!("  Gap: connections[{i}].events[{j}]: {}", issue(reason));
    }
    for level in 0..3 {
        for (i, r) in s
            .requests
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let priority = match r.outcome {
                    Outcome::PartialSuccess | Outcome::AllErrors => 0,
                    Outcome::Acknowledged | Outcome::NoAckRequired
                        if r.timeout_event_index.is_none()
                            && r.partitions.iter().all(|p| p.retry_issue.is_none()) =>
                    {
                        2
                    }
                    _ => 1,
                };
                priority == level
            })
            .take(3)
        {
            example(i, r);
        }
    }
    for (i, batch) in s
        .batches
        .iter()
        .enumerate()
        .filter(|(_, b)| b.attempts.len() > 1)
        .take(4)
    {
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
