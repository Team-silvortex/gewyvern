use super::*;

fn full_pipeline() -> String {
    let mut row = Vec::new();
    for id in 0..128 {
        row.push(send(id, -1, vec![batch(0, 0, 1)]));
    }
    for id in 0..128 {
        row.push(response(
            id,
            vec![reply(0, 0, if id % 2 == 1 { 7 } else { 0 })],
        ));
    }
    trace(vec![row; 64]).to_string()
}

fn retry_chain() -> String {
    let mut row = Vec::new();
    for i in 0..128 {
        let mut batches = Vec::new();
        let mut replies = Vec::new();
        for p in 0..64 {
            let b = batch(0, p, i32::MAX as u32);
            batches.push(if i == 0 { b } else { retry(b, 0, 2 * i - 2) });
            replies.push(reply(0, p, if i == 127 { 0 } else { 6 }));
        }
        row.push(send(i as i32, -1, batches));
        replies.reverse();
        row.push(response(i as i32, replies));
    }
    trace(vec![row]).to_string()
}

#[test]
fn maximum_pipeline_keeps_same_ids_on_64_connections_separate() {
    let r = diagnose(&full_pipeline()).unwrap();
    check_links(&r);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.requests.len(), s.batches.len()), (8192, 8192));
    assert_eq!((s.acknowledged, s.all_errors), (4096, 4096));
    assert_eq!(s.requests[8191].response_event_index, Some(255));
    assert_eq!(r.observations[63].events[255].request_index, Some(8191));
    // A one-partition event should not retain space for 64 partitions.
    let retained: usize = r
        .observations
        .iter()
        .flat_map(|row| &row.events)
        .map(|e| match &e.frame {
            Frame::ProduceRequest { partitions, .. } => partitions.capacity(),
            Frame::ProduceResponse { partitions, .. } => partitions.capacity(),
            Frame::ClientTimeout { .. } => 0,
        })
        .sum();
    assert!(
        retained <= 4 * 16_384,
        "retained {retained} slots for 16,384 entries"
    );
}

#[test]
fn simultaneous_retry_chains_do_not_wrap_or_recount_records() {
    let r = diagnose(&retry_chain()).unwrap();
    check_links(&r);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (s.retries, s.acknowledged_batches, s.acknowledged_on_retry),
        (8128, 64, 64)
    );
    assert_eq!(s.acknowledged_records, 64 * i32::MAX as u64);
    assert_eq!(r.totals.record_attempts, 8192 * i32::MAX as u64);
    assert_eq!(s.batches[63].errors, 127);
    assert_eq!(
        s.requests[127].partitions[63].response_partition_index,
        Some(0)
    );
    assert_eq!(s.multiple_acknowledgements, 0);
}

#[test]
#[ignore = "local in-memory measurement, not a CI threshold"]
fn saved_window_profile() {
    for (case, input) in [
        ("produce", sample!("produce").to_owned()),
        ("pipeline", full_pipeline()),
        ("retry", retry_chain()),
    ] {
        let sample = || {
            drop(std::hint::black_box(
                diagnose(std::hint::black_box(&input)).unwrap(),
            ))
        };
        sample();
        let mut times = [0; 21];
        for t in &mut times {
            let start = std::time::Instant::now();
            sample();
            *t = start.elapsed().as_nanos();
        }
        times.sort_unstable();
        println!("{case} bytes={} median_ns={}", input.len(), times[10]);
    }
}
