use gewyvern::evidence::mqtt::{Event, Frame, Relation, Report, State};

pub(super) const HELP: &str =
    "gewyvern evidence mqtt --report REPORT.json [--client-completed N] [--json | --review-json]
  Read a capture-mqtt v1 broker report or a separate ordered
  mqtt311_exchange_trace v1 file with both directions and local session tags.
  Only the trace can link connections, PUBLISH retries and QoS handshakes.
  --client-completed N: ordered trace only. Count completed QoS 1/2 handshakes
  in both directions, not QoS 0 or retries. A difference is not a loss count.
  Session Present and DUP are frame flags, not proof of application delivery.
  No capture, broker connection, runtime configuration or state writes.
  Exit 0: observed, including refusals; 3: gaps or no observations; 2: input error.";

pub(super) const EXPECTED: &str =
    "expected a capture-mqtt v1 report or a mqtt311_exchange_trace v1 sequence";
pub(super) const EVENT_ERROR: &str = "inconsistent MQTT event";

fn is_issue(event: &Event) -> bool {
    matches!(
        event.relation,
        Some(
            Relation::WrongStage
                | Relation::Ambiguous
                | Relation::Unmatched
                | Relation::FirstSeenDup
                | Relation::UnlinkedResume
        )
    ) || matches!(
        event.frame,
        Frame::Connack {
            return_code: 1..,
            ..
        }
    ) || matches!(&event.frame, Frame::Suback { codes, .. } if codes.contains(&128))
}

fn noteworthy(event: &Event) -> bool {
    matches!(
        event.frame,
        Frame::Connack {
            session_present: true,
            ..
        } | Frame::Publish { dup: true, .. }
    ) || matches!(
        event.relation,
        Some(Relation::RepeatedPubrec | Relation::RepeatedPubrel)
    )
}

fn example(i: usize, e: &Event) {
    let detail = match &e.frame {
        Frame::Connack {
            return_code,
            session_present,
        } => {
            format!("CONNACK: code {return_code}, Session Present {session_present}")
        }
        Frame::Publish { qos, dup, .. } => format!("PUBLISH QoS {qos}, DUP {dup}"),
        Frame::Puback { packet_id } => format!("PUBACK id {packet_id}"),
        Frame::Pubrec { packet_id } => format!("PUBREC id {packet_id}"),
        Frame::Pubrel { packet_id } => format!("PUBREL id {packet_id}"),
        Frame::Pubcomp { packet_id } => format!("PUBCOMP id {packet_id}"),
        Frame::Suback { packet_id, codes } => format!("SUBACK id {packet_id}: {codes:?}"),
        _ => return,
    };
    let relation = e.relation.map_or_else(String::new, |r| format!(" {r:?}"));
    let tx = e
        .transaction_index
        .map_or_else(String::new, |j| format!(" tx[{j}]"));
    println!(
        "  connections[{i}].events[{}] {detail}{relation}{tx}",
        e.event_index
    );
}

pub(super) fn render(report: &Report) {
    let label = super::verdict(&report.assessment, "no frames observed", "gaps");
    let t = &report.totals;
    println!("MQTT 3.1.1 evidence: {label}");
    println!(
        "  Connections: {}; frames: {}; accepted: {}; Session Present: {}; refused: {}",
        report.connections, t.frames, t.accepted, t.session_present, t.refused
    );
    let [q0, q1, q2] = t.publishes_by_qos;
    println!(
        "  PUBLISH by QoS 0/1/2: {q0}/{q1}/{q2}; DUP: {}; RETAIN: {}; payload bytes including retries: {}",
        t.dup_publishes, t.retained_publishes, t.publish_payload_bytes
    );
    println!(
        "  Observed PUBACK/PUBREC/PUBREL/PUBCOMP: {}/{}/{}/{}; refused subscription filters: {}",
        t.puback, t.pubrec, t.pubrel, t.pubcomp, t.refused_filters
    );

    if let Some(s) = &report.exchange_summary {
        println!(
            "  Ordered trace: {} linked resumptions, {} without prior context; completed QoS 1/2: {}/{} ({} across connections)",
            s.linked_resumptions,
            s.unlinked_resumptions,
            s.completed_qos1,
            s.completed_qos2,
            s.completed_across_connections
        );
        println!(
            "  Linked PUBLISH retries: {}; first seen with DUP: {}; repeated PUBREC/PUBREL: {}/{}",
            s.publish_retries, s.first_seen_dup, s.repeated_pubrec, s.repeated_pubrel
        );
        println!(
            "  Pending: {}; session reset: {}; ambiguous: {}; unmatched controls: {}; wrong stage: {}",
            s.pending, s.reset, s.ambiguous, s.unmatched_controls, s.wrong_stage_controls
        );
        if let Some(check) = &report.completion_check {
            super::comparison(check, "completed QoS 1/2 handshakes in both directions");
            println!(
                "  QoS 0 needs no acknowledgement. Retries and repeated controls do not add completions."
            );
        }
        if s.pending != 0 || s.reset != 0 {
            println!(
                "  A pending or reset handshake does not establish a timeout or a capture fault."
            );
        }
        for (index, tx) in
            super::preview::varied(s.transactions.iter().enumerate(), [5, 4], |(_, t)| {
                let resumed = t
                    .completed_at
                    .is_some_and(|at| at.connection_index != t.publish.connection_index);
                (
                    usize::from(t.state == State::Complete),
                    (t.state, t.qos, t.publish_retries != 0, resumed),
                )
            })
        {
            let end = if let Some(at) = tx.completed_at {
                format!(
                    " at connections[{}].events[{}]",
                    at.connection_index, at.event_index
                )
            } else if let Some(k) = tx.reset_at_connection_index {
                format!(" at connections[{k}]")
            } else {
                String::new()
            };
            println!(
                "  tx[{index}] connections[{}].events[{}] {:?} QoS {} id {}: {:?}{end}",
                tx.publish.connection_index,
                tx.publish.event_index,
                tx.publisher,
                tx.qos,
                tx.packet_id,
                tx.state
            );
        }
    } else {
        println!(
            "  Broker frames only: client acknowledgements, cross-socket continuity and transaction completion are unknown."
        );
        super::preview::framed_gaps(report);
    }
    let events = report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, row)| row.events.iter().map(move |event| (i, event)));
    for (i, e) in super::preview::varied(events, [6, 5], |(_, e)| {
        let group = if is_issue(e) {
            0
        } else if noteworthy(e) {
            1
        } else {
            2
        };
        (group, (e.relation, std::mem::discriminant(&e.frame)))
    }) {
        example(i, e);
    }
    println!(
        "  DUP alone does not prove a prior copy. Protocol acknowledgements do not prove application delivery. Use --json for all indexes."
    );
}
