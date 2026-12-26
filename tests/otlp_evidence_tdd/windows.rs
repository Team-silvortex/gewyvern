use super::*;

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
    let r = read(&full_http());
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
    let r = read(&doc);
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
