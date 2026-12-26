use gewyvern::evidence::Assessment;
use gewyvern::evidence::mqtt::{
    Event, Frame, InputError, MAX_REPORT_BYTES, Relation, Report, State,
};

pub(super) const HELP: &str = "gewyvern evidence mqtt --report REPORT.json [--json]
  Read a capture-mqtt v1 broker report or a separate ordered
  mqtt311_exchange_trace v1 file with both directions and local session tags.
  Only the trace can link connections, PUBLISH retries and QoS handshakes.
  Session Present and DUP are frame flags, not proof of application delivery.
  No capture, broker connection, runtime configuration or state writes.
  Exit 0: observed, including refusals; 3: gaps or no observations; 2: input error.";

pub(super) fn explain(err: InputError) -> String {
    match err {
        InputError::TooLarge => format!("MQTT report exceeds {MAX_REPORT_BYTES} bytes"),
        InputError::InvalidReport => {
            "expected a capture-mqtt v1 report or a mqtt311_exchange_trace v1 sequence".into()
        }
        InputError::InvalidConnection(i) => {
            format!("inconsistent MQTT observations at connections[{i}]")
        }
        InputError::InvalidEvent(i, j) => {
            format!("inconsistent MQTT event at connections[{i}].events[{j}]")
        }
        InputError::InconsistentCoverage => {
            "inconsistent MQTT coverage: check incomplete, counters and connection outcomes".into()
        }
    }
}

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
    let label = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps => "gaps; check coverage and unresolved exchanges",
        Assessment::NoObservations => "no frames observed",
    };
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
        let txs = s.transactions.iter().enumerate();
        for (index, tx) in txs
            .clone()
            .filter(|(_, t)| t.state != State::Complete)
            .take(5)
            .chain(txs.filter(|(_, t)| t.state == State::Complete).take(4))
        {
            let end = tx.completed_at.map_or_else(String::new, |at| {
                format!(
                    " at connections[{}].events[{}]",
                    at.connection_index, at.event_index
                )
            });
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
        for &i in report.gap_connection_indexes.iter().take(4) {
            println!(
                "  connections[{i}]: {} (gap)",
                report.observations[i].outcome
            );
        }
        if let Some(c) = &report.counters
            && report.incomplete == Some(true)
        {
            println!(
                "  TCP: {} unanchored, {} missing cookie, {} admission failures, {} invalid packets",
                c.unanchored_payload_packets,
                c.missing_cookie,
                c.admission_failures,
                c.invalid_packets
            );
        }
    }
    let events = report
        .observations
        .iter()
        .enumerate()
        .flat_map(|(i, row)| row.events.iter().map(move |event| (i, event)));
    for (i, e) in events.clone().filter(|(_, e)| is_issue(e)).take(6).chain(
        events
            .filter(|(_, e)| !is_issue(e) && noteworthy(e))
            .take(5),
    ) {
        example(i, e);
    }
    println!(
        "  DUP alone does not prove a prior copy. Protocol acknowledgements do not prove application delivery. Use --json for all indexes."
    );
}
