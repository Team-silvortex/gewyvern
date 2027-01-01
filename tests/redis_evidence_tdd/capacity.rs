use super::*;

fn full_bulk_window(bytes: u32) -> Value {
    let mut input = fixture(PIPELINE);
    let mut row = input["connections"][0].take();
    row["max_replies_per_segment"] = json!(1);
    row["server_payload_segments"] = json!(32 * (1 + bytes / 32768));
    row["replies"] = json!(vec![json!({"type":"bulk_string","bytes":bytes}); 32]);
    input["connections"] = Value::Array(
        (1..=64)
            .map(|i| {
                row["socket_cookie"] = json!(i.to_string());
                row["local_port"] = json!(51000 + i);
                row.clone()
            })
            .collect(),
    );
    input
}

fn full_timing_window() -> Value {
    let mut input = fixture(TIMING);
    let mut row = input["connections"][0].take();
    input["connections"] = Value::Array(
        (0..64)
            .map(|i| {
                row["socket_cookie"] = json!((i + 1).to_string());
                row["local_port"] = json!(51000 + i);
                for j in 0..8 {
                    row["timing"]["samples"][j]["elapsed_ns"] = json!(i * 8 + j + 1);
                }
                row.clone()
            })
            .collect(),
    );
    input
}

#[test]
fn length_and_segment_bounds_allow_one_carried_frame_but_not_two() {
    let mut input = fixture(PIPELINE);
    let large = json!({"type":"bulk_string","bytes":16777216});
    let small = json!({"type":"simple_string"});
    input["connections"][0]["max_replies_per_segment"] = json!(2);
    input["connections"][0]["replies"] = json!([large, small]);
    reject(&input);
    input["connections"][0]["server_payload_segments"] = json!(600);
    assert_eq!(read(&input).replies.bulk_bytes, 16777216);
    // Same totals; the second reply cannot begin before the first ends.
    input["connections"][0]["replies"] = json!([small, large]);
    reject(&input);
    input["connections"][0]["max_replies_per_segment"] = json!(1);
    assert_eq!(read(&input).replies.top_level, 2);
    input["connections"][0]["server_payload_segments"] = json!(1);
    input["connections"][0]["replies"] = json!([{"type":"bulk_string","bytes":65485}]);
    assert_eq!(read(&input).replies.bulk_bytes, 65485);
    input["connections"][0]["replies"][0]["bytes"] = json!(65486);
    reject(&input);
}

#[test]
fn completion_positions_must_fit_the_same_segment_and_batch_limits() {
    let small = json!({"type":"null_bulk"});
    let large = json!({"type":"bulk_string","bytes":65486});
    let deep = json!({"type":"array","elements":2,"error_frames":170});
    let mut doc = fixture(PIPELINE);
    for expensive in [large, deep] {
        // Either the bytes or the steps require two segments for this frame.
        // An earlier frame may finish before it starts. A later completion
        // cannot fit in an earlier segment, even if the total budget allows it.
        for (replies, segments, peak, valid) in [
            (json!([small, expensive]), 2, 1, true),
            (json!([expensive, small]), 2, 1, false),
            (json!([expensive, small]), 2, 2, true),
            (json!([expensive, small]), 3, 1, true),
            (json!([small, small, small, expensive]), 2, 2, false),
            (json!([small, small, expensive, small]), 2, 2, true),
            (json!([small, small, small, expensive]), 3, 2, true),
        ] {
            let row = &mut doc["connections"][0];
            row["replies"] = replies;
            row["server_payload_segments"] = json!(segments);
            row["max_replies_per_segment"] = json!(peak);
            assert_eq!(diagnose(&doc.to_string()).is_ok(), valid, "{doc}");
        }
    }
}

#[test]
fn three_bulk_replies_in_two_segments_match_the_exact_split_bounds() {
    // (body, total wire bytes). Only the byte limit can bind for three bulks.
    let sizes = [
        (0, 6),
        (32737, 32747),
        (32738, 32748),
        (65484, 65494),
        (65485, 65495),
        (65486, 65496),
    ];
    let limit = 65495;
    let mut doc = fixture(PIPELINE);
    doc["connections"][0]["server_payload_segments"] = json!(2);
    for (a, x) in sizes {
        for (b, y) in sizes {
            for (c, z) in sizes {
                let enough = x + y + z <= 2 * limit;
                let replies = [a, b, c].map(|n| json!({"type":"bulk_string","bytes":n}));
                doc["connections"][0]["replies"] = json!(replies);
                // Peak two needs the first LF in segment one. Peak three
                // needs space for that LF and both followers in segment two.
                for (peak, fits) in [(2, x <= limit), (3, 1 + y + z <= limit)] {
                    doc["connections"][0]["max_replies_per_segment"] = json!(peak);
                    assert_eq!(diagnose(&doc.to_string()).is_ok(), enough && fits, "{doc}");
                }
            }
        }
    }
}

#[test]
fn a_delayed_line_feed_can_put_two_completions_in_the_later_segment() {
    // A greedy split completes these in separate segments. The first frame
    // may instead finish with just its LF alongside the entire second frame.
    let mut doc = fixture(PIPELINE);
    let row = &mut doc["connections"][0];
    row["replies"] = json!([{"type":"null_bulk"},{"type":"bulk_string","bytes":65484}]);
    row["server_payload_segments"] = json!(2);
    row["max_replies_per_segment"] = json!(2);
    assert_eq!(read(&doc).replies.top_level, 2);
    doc["connections"][0]["replies"][1]["bytes"] = json!(65485);
    reject(&doc);
}

#[test]
fn segment_step_budget_is_not_the_number_of_body_bytes() {
    let mut input = fixture(PIPELINE);
    let array = json!({"type":"array","elements":128,"error_frames":0});
    input["connections"][0]["replies"] = json!([array, array]);
    input["connections"][0]["max_replies_per_segment"] = json!(2);
    reject(&input);
    input["connections"][0]["server_payload_segments"] = json!(2);
    assert_eq!(read(&input).replies.arrays, 2);
}

#[test]
fn full_map_and_full_batches_keep_exact_totals_and_bound_examples() {
    let mut input = full_bulk_window(16777216);
    let report = read(&input);
    assert_eq!(report.replies.bulk_bytes, 32u64 << 30);
    assert_eq!(report.replies.top_level, 2048);
    assert!(report.batched_connection_indexes.is_empty());
    let mut extra = input["connections"][0].clone();
    extra["socket_cookie"] = json!("65");
    input["connections"].as_array_mut().unwrap().push(extra);
    reject(&input);
    input["connections"].as_array_mut().unwrap().truncate(2);
    for i in 0..2 {
        let row = &mut input["connections"][i];
        row["max_replies_per_segment"] = json!(32);
        row["server_payload_segments"] = json!(1);
        row["replies"] = json!(vec![json!({"type":"error"}); 32]);
    }
    let report = read(&input);
    assert_eq!(report.replies.errors, 64);
    assert_eq!(report.error_examples.len(), 32);
    input["connections"][1]["replies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"error"}));
    reject(&input);
}

#[test]
fn full_serial_window_keeps_only_measured_samples_when_one_socket_loses_association() {
    let mut input = full_timing_window();
    let all = read(&input).timing_summary.unwrap();
    assert_eq!(all.elapsed_ns.samples, 512);
    assert_eq!(all.elapsed_ns.p50_ns, Some(256));
    assert_eq!(all.elapsed_ns.p95_ns, Some(487));
    assert_eq!(all.elapsed_ns.p99_ns, Some(507));
    assert_eq!(all.by_command["GET"].error_replies, 64);
    input["connections"][63]["timing"] =
        json!({"status":"unavailable","reason":"unmatched_frames"});
    let report = read(&input);
    let retained = report.timing_summary.unwrap();
    assert_eq!(report.replies.top_level, 512);
    assert_eq!(retained.elapsed_ns.samples, 504);
    assert_eq!(retained.elapsed_ns.error_replies, 63);
    assert_eq!(retained.uncorrelated_replies, 8);
    let slow = retained.elapsed_ns.slowest.unwrap();
    assert_eq!(
        (
            slow.connection_index,
            slow.reply_index,
            slow.request.elapsed_ns
        ),
        (62, 7, 504)
    );
}

#[test]
#[ignore = "explicit offline release measurement; no wall-clock CI threshold"]
fn saved_window_profile() {
    for (case, input) in [
        ("small", full_bulk_window(1)),
        ("large", full_bulk_window(16777216)),
        ("timed", full_timing_window()),
    ] {
        let text = input.to_string();
        drop(input);
        assert!(text.len() as u64 <= MAX_REPORT_BYTES);
        let warm = diagnose(&text).unwrap();
        let count = warm.replies.top_level;
        let bytes = warm.replies.bulk_bytes;
        drop(warm);
        let mut samples = [std::time::Duration::ZERO; 7];
        for t in &mut samples {
            let start = std::time::Instant::now();
            let r = diagnose(std::hint::black_box(&text)).unwrap();
            *t = start.elapsed();
            assert_eq!((r.replies.top_level, r.replies.bulk_bytes), (count, bytes));
        }
        samples.sort_unstable();
        eprintln!(
            "RESP2 {case}: {} input bytes, {count} frames, {bytes} declared bulk bytes, median of 7: {:?}",
            text.len(),
            samples[3]
        );
    }
}
