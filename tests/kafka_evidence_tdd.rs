use gewyvern::evidence::Assessment;
use gewyvern::evidence::kafka::{
    AttemptRef, Frame, InputError, Issue, MAX_REPORT_BYTES, Outcome, PartitionOutcome, Report,
    RetryIssue, diagnose,
};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/fixtures/kafka-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

#[path = "kafka_evidence_tdd/association.rs"]
mod association;
#[path = "kafka_evidence_tdd/limits.rs"]
mod limits;
#[path = "kafka_evidence_tdd/retry.rs"]
mod retry_links;
#[path = "kafka_evidence_tdd/windows.rs"]
mod windows;

fn batch(topic: u32, partition: u32, count: u32) -> Value {
    json!({"topic_index":topic,"partition":partition,"record_count":count})
}

fn reply(topic: u32, partition: u32, code: i16) -> Value {
    json!({"topic_index":topic,"partition":partition,"error_code":code})
}

fn send(id: i32, acks: i16, batches: Vec<Value>) -> Value {
    json!({"type":"produce_request","correlation_id":id,"acks":acks,"partitions":batches})
}

fn response(id: i32, replies: Vec<Value>) -> Value {
    json!({"type":"produce_response","correlation_id":id,"partitions":replies})
}

fn timeout(id: i32, at: usize) -> Value {
    json!({"type":"client_timeout","correlation_id":id,"request_event_index":at})
}

fn retry(mut b: Value, connection: usize, event: usize) -> Value {
    b["retry_of"] = json!({"connection_index":connection,"event_index":event});
    b
}

fn trace(rows: Vec<Vec<Value>>) -> Value {
    let connections: Vec<_> = rows
        .into_iter()
        .map(|events| json!({"events": events}))
        .collect();
    json!({"schema_version":1,"kind":"kafka_produce_exchange_trace","connections":connections})
}

fn read(rows: Vec<Vec<Value>>) -> Report {
    let report = diagnose(&trace(rows).to_string()).unwrap();
    check_links(&report);
    report
}

// Verify both directions of every link, independently of each verdict.
fn check_links(report: &Report) {
    let s = report.exchange_summary.as_ref().unwrap();
    assert_eq!(
        s.leader_acknowledgements + s.all_isr_acknowledgements,
        s.acknowledged_partitions
    );
    assert_eq!(s.requests.len(), report.totals.produce_requests);
    assert_eq!(
        s.requests.len(),
        s.acknowledged
            + s.partial_success
            + s.all_errors
            + s.no_ack_required
            + s.pending
            + s.timed_out
            + s.incomplete
            + s.ambiguous
    );
    assert_eq!(
        report.totals.batch_attempts,
        s.acknowledged_partitions
            + s.partition_errors
            + s.unknown_partitions
            + s.unconfirmed_partitions
    );
    assert_eq!(
        report.totals.batch_attempts,
        s.batches.len() + s.retries + s.unlinked_retries
    );
    for (i, r) in s.requests.iter().enumerate() {
        let row = &report.observations[r.request_at.connection_index];
        let start = &row.events[r.request_at.event_index];
        assert_eq!(start.request_index, Some(i));
        let Frame::ProduceRequest {
            correlation_id,
            acks,
            partitions,
        } = &start.frame
        else {
            unreachable!()
        };
        assert_eq!((*correlation_id, *acks), (r.correlation_id, r.acks));
        assert_eq!(partitions.len(), r.partitions.len());
        if let Some(j) = r.timeout_event_index {
            assert_eq!(row.events[j].request_index, Some(i));
            assert!(j > r.request_at.event_index);
        }
        if let Some(j) = r.response_event_index {
            assert!(j > r.request_at.event_index);
            let response = &row.events[j];
            assert_eq!(response.request_index, Some(i));
            let Frame::ProduceResponse {
                correlation_id,
                partitions,
            } = &response.frame
            else {
                unreachable!()
            };
            assert_eq!(*correlation_id, r.correlation_id);
            let mut seen = response.unexpected_partition_indexes.clone();
            for p in &r.partitions {
                if let Some(k) = p.response_partition_index {
                    seen.push(k);
                    let reply = &partitions[k];
                    assert_eq!(
                        (p.topic_index, p.partition),
                        (reply.topic_index, reply.partition)
                    );
                    assert_eq!(p.error.as_ref().map_or(0, |e| e.code), reply.error_code);
                } else {
                    assert_eq!(p.outcome, PartitionOutcome::Unknown);
                }
            }
            seen.sort_unstable();
            assert_eq!(seen, (0..partitions.len()).collect::<Vec<_>>());
        }
    }
    for (i, b) in s.batches.iter().enumerate() {
        assert!(!b.attempts.is_empty());
        for a in &b.attempts {
            let p = &s.requests[a.request_index].partitions[a.partition_index];
            assert_eq!(p.batch_index, Some(i));
            assert_eq!(
                (p.topic_index, p.partition, p.record_count),
                (b.topic_index, b.partition, b.record_count)
            );
        }
    }
}

#[test]
fn one_response_is_not_one_success_or_one_record() {
    let r = diagnose(sample!("produce")).unwrap();
    check_links(&r);
    assert_eq!((r.kind, r.schema_version), ("kafka_evidence", 1));
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (r.totals.produce_requests, r.totals.produce_responses),
        (4, 3)
    );
    assert_eq!(
        (
            s.acknowledged,
            s.partial_success,
            s.no_ack_required,
            s.all_errors
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(
        (
            s.acknowledged_partitions,
            s.partition_errors,
            s.unconfirmed_partitions
        ),
        (5, 3, 1)
    );
    assert_eq!((r.totals.batch_attempts, r.totals.record_attempts), (9, 40));
    assert_eq!(
        (
            s.batches.len(),
            s.acknowledged_batches,
            s.acknowledged_records
        ),
        (7, 5, 19)
    );
    assert_eq!((s.retries, s.acknowledged_on_retry), (2, 2));
    assert_eq!(
        (s.leader_acknowledgements, s.all_isr_acknowledgements),
        (2, 3)
    );
    assert_eq!(
        s.batches[1].first_acknowledged_attempt,
        Some(AttemptRef {
            request_index: 3,
            partition_index: 0
        })
    );
    assert_eq!(s.requests[0].outcome, Outcome::PartialSuccess);
    assert_eq!(s.requests[0].response_event_index, Some(3));
    assert_eq!(
        s.requests[0].partitions[0].response_partition_index,
        Some(2)
    );
    assert_eq!(
        s.requests[0].partitions[2].response_partition_index,
        Some(0)
    );
    assert_eq!(s.requests[1].outcome, Outcome::NoAckRequired);
    assert_eq!(s.requests[2].outcome, Outcome::AllErrors);
    let e = s.requests[2].partitions[0].error.as_ref().unwrap();
    assert_eq!(
        (e.code, e.name, e.retriable),
        (20, Some("NOT_ENOUGH_REPLICAS_AFTER_APPEND"), Some(true))
    );
    assert_eq!(
        s.requests[2].partitions[1]
            .error
            .as_ref()
            .unwrap()
            .retriable,
        Some(false)
    );
    assert_eq!(s.requests[3].partitions[1].batch_index, Some(6));
    assert_eq!(
        s.batches[1].attempts,
        [
            AttemptRef {
                request_index: 0,
                partition_index: 1
            },
            AttemptRef {
                request_index: 3,
                partition_index: 0
            }
        ]
    );
    assert_eq!(
        s.errors_by_code.into_iter().collect::<Vec<_>>(),
        [(6, 1), (20, 1), (87, 1)]
    );
}

#[test]
fn missing_extra_and_unmatched_evidence_keep_the_other_results() {
    let r = diagnose(sample!("gaps")).unwrap();
    check_links(&r);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.incomplete,
            s.timed_out,
            s.pending,
            s.out_of_order_responses
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(
        (
            s.acknowledged_partitions,
            s.partition_errors,
            s.unknown_partitions
        ),
        (2, 2, 3)
    );
    assert_eq!(s.requests[0].outcome, Outcome::Incomplete);
    assert_eq!(
        s.requests[0].partitions[2].outcome,
        PartitionOutcome::Unknown
    );
    assert_eq!((s.partial_success, s.unexpected_partitions), (0, 1));
    assert_eq!(r.observations[0].events[0].issue, Some(Issue::NoRequest));
    assert_eq!(
        r.observations[0].events[2].unexpected_partition_indexes,
        [2]
    );
    assert_eq!(
        s.requests[1].partitions[0].retry_issue,
        Some(RetryIssue::ChangedCount)
    );
    assert_eq!((s.acknowledged_batches, s.acknowledged_records), (1, 4));
    assert_eq!(r.observations[1].events[2].issue, Some(Issue::OutOfOrder));
    assert_eq!(s.requests[4].response_event_index, Some(2));
}

#[test]
fn codes_are_not_producer_behavior_or_record_loss() {
    for (code, retriable) in [
        (6, Some(true)),
        (7, Some(true)),
        (10, Some(false)),
        (19, Some(true)),
        (20, Some(true)),
        (29, Some(false)),
        (46, Some(false)),
        (87, Some(false)),
        (-1, Some(false)),
        (32767, None),
    ] {
        let mut p = reply(0, 1, code);
        p["base_offset"] = json!(173);
        let r = read(vec![vec![
            send(5, -1, vec![batch(0, 1, 100)]),
            response(5, vec![p]),
        ]]);
        assert_eq!(r.assessment, Assessment::Observed);
        let s = r.exchange_summary.unwrap();
        assert_eq!(
            (s.retries, s.acknowledged_records, s.client_timeouts),
            (0, 0, 0)
        );
        assert_eq!(s.requests[0].outcome, Outcome::AllErrors);
        let e = s.requests[0].partitions[0].error.as_ref().unwrap();
        assert_eq!((e.code, e.retriable), (code, retriable));
        assert_eq!(e.name.is_some(), retriable.is_some());
    }
}

#[test]
fn empty_evidence_is_not_observed_and_orphans_are_gaps() {
    for rows in [vec![], vec![vec![]]] {
        let r = read(rows);
        assert_eq!(r.assessment, Assessment::NoObservations);
        assert!(r.observations.iter().all(|r| r.outcome == "empty"));
    }
    let r = read(vec![vec![response(1, vec![reply(0, 0, 0)])]]);
    assert_eq!(r.assessment, Assessment::Gaps);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.requests.len(),
            s.acknowledged_partitions,
            s.unlinked_events
        ),
        (0, 0, 1)
    );
}
