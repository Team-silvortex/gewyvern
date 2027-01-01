use gewyvern::evidence::amqp::{
    DeliverySettlementCheck, DeliverySettlementReport, Frame, InputError, Issue, MAX_REPORT_BYTES,
    Operation, Outcome, Report, Request, Side,
};

pub(super) const HELP: &str = "gewyvern evidence amqp --report REPORT.json [--client-completed N] [--client-settled-deliveries N] [--json | --review-json]
  Read one redacted amqp091_exchange_trace v1. Match publisher confirms
  separately from consumer acknowledgements, rejects and requests to requeue.
  Scope tags to the connection, channel, lifetime and sender. Link a later
  redelivery only with independent evidence. No message bodies or queue names.
  --client-completed N: publishes with a linked broker ACK or NACK.
  --client-settled-deliveries N: deliveries with a client ACK, NACK or Reject.
  Count settled items, not frames. Use either or both. No automatic ACKs.
  No network, broker, capture, retries or runtime state writes.
  Exit 0: observed, including negative replies; 3: gaps or no requests; 2: input error.";

pub(super) fn explain(err: InputError) -> String {
    match err {
        InputError::TooLarge => format!("AMQP report exceeds {MAX_REPORT_BYTES} bytes"),
        InputError::InvalidEvent(i, j) => format!(
            "check channel, tag, disposition and references at connections[{i}].events[{j}]"
        ),
        _ => "expected a redacted amqp091_exchange_trace v1 with ordered channel events".into(),
    }
}

fn issue(i: Issue) -> &'static str {
    match i {
        Issue::RetiredChannel => "event for a retired channel",
        Issue::MissingClose => "new channel epoch without observed close",
        Issue::ConfirmModeLost => "confirm mode changed without a new channel",
        Issue::MissingPublishSequence => "missing publisher sequence",
        Issue::ReusedConsumer => "reused consumer index",
        Issue::UnmatchedConsumeOk => "no pending subscription for consume-ok",
        Issue::UnknownConsumer => "no active subscription for delivery",
        Issue::DuplicateTag => "duplicate tag",
        Issue::NonMonotonicTag => "out-of-order tag allocation",
        Issue::UnknownTag => "unknown tag",
        Issue::AlreadySettled => "already settled tag",
        Issue::NoAckExpected => "unexpected disposition for automatic acknowledgement",
        Issue::AmbiguousTag => "ambiguous tag",
        Issue::NoOutstandingDeliveries => "no outstanding delivery for multi-ack or multi-nack",
        Issue::UnlinkedReturn => "return without a matching mandatory publish",
        Issue::InvalidRedeliveryLink => "no matching requeue request",
        Issue::RepeatedRedeliveryLink => "requeue request already has a redelivery link",
    }
}

fn example(index: usize, r: &Request) {
    let at = r.request_at;
    let label = match r.operation {
        Operation::Publish {
            publish_sequence, ..
        } => publish_sequence
            .map_or_else(|| "publish".to_owned(), |t| format!("publish seq={}", t.0)),
        Operation::Consume { consumer_index, .. } => format!("consume consumer[{consumer_index}]"),
        Operation::Delivery {
            delivery_tag,
            consumer_index,
            ..
        } => format!("deliver tag={} consumer[{consumer_index}]", delivery_tag.0),
    };
    let verdict = match r.outcome {
        Outcome::Confirmed => "broker ack",
        Outcome::PublishNacked => "broker nack",
        Outcome::ConfirmNotRequested => "confirm not requested",
        Outcome::ConsumeOk => "consume-ok",
        Outcome::NoWait => "no-wait, no reply expected",
        Outcome::DeliveryAcked => "client ack",
        Outcome::DeliveryNacked => "client nack",
        Outcome::Rejected => "client reject",
        Outcome::AutoAck => "auto-ack, no client ack expected",
        Outcome::Pending => "pending",
        Outcome::ClosedUnresolved => "channel closed, outcome unknown",
        Outcome::Superseded => "new epoch, no close observed",
        Outcome::Ambiguous => "ambiguous",
        Outcome::MissingContext => "missing context",
    };
    print!(
        "  request[{index}] connections[{}].events[{}] channel={} epoch={} {label}: {verdict}",
        at.connection_index, at.event_index, r.channel, r.epoch
    );
    if let Some(j) = r.response_event_index {
        print!(" at events[{j}]");
    }
    if let Some(j) = r.close_event_index {
        print!("; close at events[{j}]");
    }
    match r.operation {
        Operation::Publish {
            return_event_index: Some(j),
            ..
        } => print!("; returned at events[{j}]"),
        Operation::Delivery {
            redelivered,
            redelivery_of_request_index,
            requeue,
            ..
        } => {
            if let Some(b) = requeue {
                print!("; requeue={b}");
            }
            if let Some(i) = redelivery_of_request_index {
                print!("; redelivery of request[{i}]");
            } else if redelivered {
                print!("; redelivered flag only");
            }
        }
        _ => {}
    }
    println!();
}

fn priority(r: &Request) -> usize {
    match r.operation {
        Operation::Publish {
            return_event_index: Some(_),
            ..
        }
        | Operation::Delivery {
            redelivered: true, ..
        } => 0,
        _ => match r.outcome {
            Outcome::Rejected | Outcome::DeliveryNacked | Outcome::PublishNacked => 1,
            Outcome::Ambiguous
            | Outcome::MissingContext
            | Outcome::ClosedUnresolved
            | Outcome::Superseded
            | Outcome::Pending => 2,
            _ => 3,
        },
    }
}

pub(super) fn render(report: &Report) {
    render_report(report, None);
}

pub(super) fn observed_secondary(checked: &DeliverySettlementReport) -> u64 {
    checked
        .delivery_settlement_check
        .observed_settled_deliveries
}

pub(super) fn render_checked(checked: &DeliverySettlementReport) {
    render_report(&checked.report, Some(&checked.delivery_settlement_check));
}

fn render_report(report: &Report, deliveries: Option<&DeliverySettlementCheck>) {
    let assessment = super::verdict(&report.assessment, "no requests", "gaps");
    let Some(s) = &report.exchange_summary else {
        return;
    };
    let t = &report.totals;
    println!(
        "AMQP 0-9-1 evidence: {assessment} (connections: {}; channel lifetimes: {})",
        report.connections, s.channel_lifetimes
    );
    println!(
        "  Publishes: {}; broker ack: {}; broker nack: {}; confirm not requested: {}",
        t.publishes, s.confirmed, s.publish_nacked, s.confirm_not_requested
    );
    println!(
        "  Returns: {}; linked: {}; returned and confirmed: {}",
        t.returns, s.linked_returns, s.confirmed_returns
    );
    println!(
        "  Subscriptions: {}; consume-ok: {}; no-wait: {}",
        t.consumes, s.consume_ok, s.no_wait
    );
    println!(
        "  Deliveries: {}; client ack: {}; client nack: {}; reject: {}; auto-ack: {}",
        t.deliveries, s.delivery_acked, s.delivery_nacked, s.rejected, s.auto_ack
    );
    if let Some(check) = &report.completion_check {
        super::comparison(
            check,
            "publishes with a broker ACK or NACK, not returns alone",
        );
    }
    if let Some(check) = deliveries {
        let detail = super::preview::count_detail(&check.relation, check.absolute_difference);
        println!(
            "  Delivery comparison: {} client vs {} observed manual dispositions (ACK, NACK or Reject); {detail}.",
            check.client_settled_deliveries, check.observed_settled_deliveries
        );
    }
    if report.completion_check.is_some() || deliveries.is_some() || s.events_with_issues > 0 {
        println!(
            "  Disposition frames (including unlinked): broker {}; client {}. A frame can settle zero, one or several items.",
            t.broker_acks + t.broker_nacks,
            t.client_acks + t.client_nacks + t.client_rejects
        );
    }
    println!(
        "  Requeue requested: {}; without requeue: {}; redelivered flags: {}; linked redeliveries: {}",
        s.requeue_requested, s.without_requeue, t.redelivered_flags, s.linked_redeliveries
    );
    println!(
        "  Pending: {}; closed unresolved: {}; superseded: {}; ambiguous: {}; missing context: {}; events with issues: {}",
        s.pending,
        s.closed_unresolved,
        s.superseded,
        s.ambiguous,
        s.missing_context,
        s.events_with_issues
    );
    let events = report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, row)| row.events.iter().map(move |e| (i, e)));
    let bulk = events.clone().filter_map(|(i, e)| {
        if e.request_indexes.len() < 2 {
            return None;
        }
        let (side, method) = match e.marker.frame {
            Frame::BasicAck { from, .. } => (from, "ACK"),
            Frame::BasicNack { from, .. } => (from, "NACK"),
            _ => return None,
        };
        Some((i, e, side, method))
    });
    for (i, e, side, method) in
        super::preview::varied(bulk, [4], |&(_, _, side, method)| (0, (side, method)))
    {
        let (sender, unit) = match side {
            Side::Broker => ("broker", "publishes"),
            Side::Client => ("client", "deliveries"),
        };
        let count = e.request_indexes.len();
        let shown = &e.request_indexes[..count.min(4)];
        let more = if count > shown.len() { " ..." } else { "" };
        println!(
            "  connections[{i}].events[{}] channel={} epoch={} {sender} {method}: {count} {unit}; request indexes {shown:?}{more}",
            e.event_index, e.marker.channel, e.marker.epoch
        );
    }
    let issues = events.flat_map(|(i, e)| e.issues.iter().map(move |why| (i, e, *why)));
    for (i, event, reason) in super::preview::varied(issues, [5], |&(_, _, reason)| (0, reason)) {
        println!(
            "  Gap: connections[{i}].events[{}] channel={} epoch={}: {}",
            event.event_index,
            event.marker.channel,
            event.marker.epoch,
            issue(reason)
        );
    }
    for (i, r) in super::preview::varied(s.requests.iter().enumerate(), [3; 4], |(_, r)| {
        let linked = matches!(
            r.operation,
            Operation::Delivery {
                redelivery_of_request_index: Some(_),
                ..
            }
        );
        (priority(r), (r.outcome, linked))
    }) {
        example(i, r);
    }
    println!(
        "  A broker ack does not prove routing or consumption. A requeue request is not proof of redelivery. Use --json for all links."
    );
}
