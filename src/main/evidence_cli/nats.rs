use gewyvern::evidence::nats::{Event, Issue, Outcome, Report};

pub(super) const HELP: &str = "gewyvern evidence nats --report REPORT.json [--json]
  Read a capture-nats v1 report for MSG/HMSG sizes, or an independent
  nats_core_exchange_trace v1 for subscriptions, queue groups and replies.
  A response publication is not its receipt. No message bodies, subject
  names, network, broker, capture, runtime configuration or state writes.
  Exit 0: observed, including explicit negative outcomes; 3: gaps or no observations; 2: input error.";

pub(super) const EXPECTED: &str = "expected a capture-nats report or nats_core_exchange_trace v1";
pub(super) const EVENT_ERROR: &str = "check NATS sizes, order and frame fields";

fn explain_issue(issue: Issue) -> &'static str {
    match issue {
        Issue::MissingUnsubscribe => "SID replaced without an observed end",
        Issue::ReusedSid => "reused SID without a new epoch",
        Issue::UnknownSid => "unknown SID",
        Issue::RetiredSubscription => "inactive subscription or wrong epoch",
        Issue::FilterMismatch => "delivery does not match subscription",
        Issue::MissingPublish => "no earlier publication reference",
        Issue::PublishMismatch => "subject, reply or sizes disagree with publication",
        Issue::SubscriptionTooNew => "subscription starts after publication",
        Issue::DuplicateDelivery => "repeat delivery to the same subscription",
        Issue::QueueConflict => "another member of the same queue group",
        Issue::UnknownRequest => "no matching request",
        Issue::AmbiguousInbox => "reply subject reused; need a request reference",
        Issue::ReplyMismatch => "reply subject disagrees with request",
        Issue::WrongRequester => "not the requester connection",
        Issue::ConflictingTerminal => "conflicting request outcome",
    }
}

pub(super) fn render(report: &Report) {
    let verdict = super::verdict(&report.assessment, "no observations", "gaps");
    let t = &report.totals;
    println!(
        "Core NATS evidence: {verdict} (connections: {})",
        report.connections
    );
    println!(
        "  Messages: {}; MSG: {}; HMSG: {}; empty payloads: {}; payload bytes: {}; header bytes: {}",
        t.messages,
        t.messages - t.header_messages,
        t.header_messages,
        t.empty_payloads,
        t.payload_bytes,
        t.header_bytes
    );
    let Some(s) = &report.exchange_summary else {
        for &i in report.gap_connection_indexes.iter().take(5) {
            println!(
                "  Gap: connections[{i}]: {}",
                report.observations[i].outcome
            );
        }
        if let Some(counters) = &report.counters
            && counters != &Default::default()
        {
            println!(
                "  Capture gaps: unanchored: {}; missing cookie: {}; admission failures: {}; invalid packets: {}",
                counters.unanchored_payload_packets,
                counters.missing_cookie,
                counters.admission_failures,
                counters.invalid_packets
            );
        }
        println!(
            "  Delivery sizes only. No subscription, queue group, request or status evidence."
        );
        return;
    };
    println!(
        "  Publishes: {}; subscriptions: {}; linked ordinary: {}; linked queue: {}; unlinked messages: {}",
        s.publishes.len(),
        s.subscriptions.len(),
        s.ordinary_deliveries,
        s.queue_deliveries,
        s.unlinked_messages
    );
    println!(
        "  Requests: {}; answered: {}; no responders: {}; timed out: {}; pending: {}",
        s.requests.len(),
        s.answered,
        s.no_responders,
        s.timed_out,
        s.pending
    );
    println!(
        "  Responses published: {}; distinct replies received: {}; late replies: {}",
        s.responses_published, s.replies_received, s.late_replies
    );
    println!(
        "  Queue conflicts: {}; duplicate deliveries: {}; events with issues: {}",
        s.queue_conflicts, s.duplicate_deliveries, s.events_with_issues
    );
    for (i, j, order, issue) in report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, row)| {
            row.events.iter().filter_map(move |e| {
                if let Event::Exchange {
                    event_index,
                    marker,
                    links,
                } = e
                {
                    links
                        .issues
                        .first()
                        .map(|&issue| (i, *event_index, marker.order, issue))
                } else {
                    None
                }
            })
        })
        .take(5)
    {
        println!(
            "  Gap: connections[{i}].events[{j}] order={order}: {}",
            explain_issue(issue)
        );
    }
    for (i, r) in super::examples(&s.requests, [3, 3], |r| {
        usize::from(r.outcome == Outcome::Answered && r.reply_orders.len() <= 1)
    }) {
        let p = &s.publishes[r.publish_index].at;
        let outcome = match r.outcome {
            Outcome::Answered => "answered",
            Outcome::Pending => "pending",
            Outcome::NoResponders => "no responders (503)",
            Outcome::TimedOut => "timed out",
        };
        print!(
            "  request[{i}] connections[{}].events[{}] order={}: {outcome}; replies: {}; late: {}",
            p.connection_index,
            p.event_index,
            p.order,
            r.reply_orders.len(),
            r.late_reply_orders.len()
        );
        if let Some(order) = r.response_publish_orders.first() {
            print!("; first response published={order}");
        }
        if let Some(order) = r.reply_orders.first() {
            print!("; first receipt={order}");
        } else if let Some(order) = r.terminal_order {
            print!("; terminal order={order}");
        }
        if let Some(order) = r.late_reply_orders.first() {
            print!("; first late receipt={order}");
        }
        println!();
    }
    let publications = || s.publishes.iter().enumerate();
    let fanout = publications().filter(|(_, p)| p.delivery_orders.len() > 1);
    let single = publications().filter(|(_, p)| p.delivery_orders.len() == 1);
    for (i, p) in fanout.chain(single).take(3) {
        println!(
            "  publish[{i}] order={}: {} linked {}",
            p.at.order,
            p.delivery_orders.len(),
            if p.delivery_orders.len() == 1 {
                "delivery"
            } else {
                "deliveries"
            }
        );
        // Resolve only the bounded text preview. JSON already carries the
        // complete reverse links; no full routing index is needed here.
        for order in p.delivery_orders.iter().take(4) {
            if let Some(sub) = s
                .subscriptions
                .iter()
                .find(|sub| sub.delivery_orders.binary_search(order).is_ok())
            {
                print!(
                    "    order={order}: connections[{}] sid={} epoch={} ",
                    sub.at.connection_index, sub.sid, sub.epoch
                );
                match sub.queue {
                    Some(q) => println!("queue[{q}]"),
                    None => println!("ordinary"),
                }
            }
        }
    }
    println!("  Observed deliveries do not prove processing. Use --json for all links.");
}
