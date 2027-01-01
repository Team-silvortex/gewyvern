use super::*;
use gewyvern::evidence::otlp::{compare_rejected_exports, diagnose_with_client_completed};

fn reconcile(doc: &Value, completed: u64, rejected: u64) -> Report {
    let report = diagnose_with_client_completed(&doc.to_string(), completed).unwrap();
    let checked = compare_rejected_exports(report, rejected).unwrap();
    assert_eq!(
        checked
            .report
            .completion_check
            .as_ref()
            .unwrap()
            .absolute_difference,
        0
    );
    assert_eq!(checked.export_rejection_check.absolute_difference, 0);
    checked.report
}

#[test]
fn a_response_marker_before_the_terminal_status_does_not_settle_an_export() {
    // Count only at the terminal event, not the response DATA marker.
    // gRPC connection 0 has trailers-only failure 14; connection 1 has
    // a warning and an all-rejected batch. Both reuse stream IDs 1 and 3.
    for (raw, connection, terminals, refusals) in [
        (GRPC, 0, &[10, 11, 13][..], &[13][..]),
        (GRPC, 1, &[4, 9], &[9]),
        (HTTP2, 0, &[6, 9, 12], &[6]),
    ] {
        let src = fixture(raw);
        let events = src["source"]["connections"][connection]["events"]
            .as_array()
            .unwrap();
        for end in 0..events.len() {
            let mut doc = src.clone();
            doc["source"]["connections"] = json!([{"events":&events[..=end]}]);
            for list in ["requests", "responses"] {
                doc[list].as_array_mut().unwrap().retain_mut(|mark| {
                    let local = mark["at"]["connection_index"] == connection
                        && mark["at"]["event_index"].as_u64().unwrap() <= end as u64;
                    mark["at"]["connection_index"] = json!(0);
                    local
                });
            }
            let count = |indices: &[usize]| indices.iter().filter(|&&i| i <= end).count() as u64;
            let report = reconcile(&doc, count(terminals), count(refusals));
            if end + 1 == events.len() {
                assert_eq!(report.assessment, Assessment::Observed);
            }
        }
    }
}

fn full_http2() -> Value {
    let mut events = Vec::new();
    for id in (1..256).step_by(2) {
        events.push(json!({"from":"client","frame":{"type":"request_headers","stream_id":id,"end_stream":true}}));
    }
    for id in (1..256).step_by(2).rev() {
        events.push(json!({"from":"server","frame":{"type":"response_headers","stream_id":id,"status":200,"end_stream":true}}));
    }
    let mut requests = Vec::new();
    let mut responses = Vec::new();
    for i in 0..64 {
        for j in 0..128 {
            let at = |event| json!({"connection_index":i,"stream_id":2*j+1,"event_index":event});
            requests.push(json!({"at":at(j),"signal":"traces","sent_items":0}));
            responses.push(json!({"at":at(255-j),"signal":"traces"}));
        }
    }
    responses.reverse();
    json!({"kind":"otlp_exchange_trace","schema_version":1,
        "source":{"kind":"http2_exchange_trace","schema_version":1,"connections":vec![json!({"events":events});64]},
        "requests":requests,"responses":responses})
}

fn full_http() -> Value {
    let mut doc = single_http(200);
    let row = &mut doc["source"]["connections"][0];
    let mut tx = row["transactions"][0].clone();
    tx["interim_statuses"] = json!([]);
    row["transactions"] = json!(vec![tx; 8]);
    row["first_transaction_index"] = json!(u32::MAX);
    let mut rows = Vec::new();
    let mut requests = Vec::new();
    let mut responses = Vec::new();
    for i in 0..64 {
        row["socket_cookie"] = json!((i + 1).to_string());
        rows.push(row.clone());
        for j in 0..8 {
            let at = json!({"connection_index":i,"socket_transaction_index":u64::from(u32::MAX)+j});
            requests.push(json!({"at":at,"signal":"metrics","sent_items":i64::MAX.to_string()}));
            responses.push(json!({"at":at,"signal":"metrics","partial_success":{"rejected_data_points":i64::MAX-1}}));
        }
    }
    doc["source"]["connections"] = json!(rows);
    doc["requests"] = json!(requests);
    doc["responses"] = json!(responses);
    doc
}

#[test]
fn rolling_transaction_and_sum_exceed_u32_and_u64_without_rounding_or_wrap() {
    let r = reconcile(&full_http(), 512, 512);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.partial_rejection, 512);
    assert_eq!(s.requests[511].link.transaction_index, Some(7));
    assert_eq!(s.requests[511].accepted_items, Some(Items(1)));
    let values = json!(s.by_signal);
    let n = i64::MAX as u128;
    assert_eq!(values["metrics"]["known_sent_items"], (512 * n).to_string());
    assert_eq!(values["metrics"]["known_accepted_items"], "512");
    assert_eq!(
        values["metrics"]["known_rejected_items"],
        (512 * (n - 1)).to_string()
    );
}

#[test]
fn maximum_reverse_order_window_and_one_marker_too_many() {
    let mut doc = full_http2();
    let r = reconcile(&doc, 8192, 0);
    assert_eq!(r.assessment, Assessment::Observed);
    let s = r.exchange_summary.unwrap();
    assert_eq!(s.full_success, 8192);
    assert_eq!(
        s.requests[8191]
            .response
            .as_ref()
            .unwrap()
            .response_marker_index,
        0
    );
    assert_eq!(
        s.requests[0]
            .response
            .as_ref()
            .unwrap()
            .response_marker_index,
        8191
    );
    for key in ["requests", "responses"] {
        let list = doc[key].as_array_mut().unwrap();
        list.push(list[0].clone());
        assert_eq!(
            diagnose(&doc.to_string()).unwrap_err(),
            InputError::InvalidReport
        );
        doc[key].as_array_mut().unwrap().pop();
    }
}

#[test]
#[ignore = "local in-memory measurement, not a CI threshold"]
fn saved_window_profile() {
    for (name, input) in [
        ("http", full_http()),
        ("http2", full_http2()),
        ("grpc", fixture(GRPC)),
    ] {
        let text = input.to_string();
        let sample = || {
            drop(std::hint::black_box(
                diagnose(std::hint::black_box(&text)).unwrap(),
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
        println!("{name} bytes={} median_ns={}", text.len(), times[10]);
    }
}
