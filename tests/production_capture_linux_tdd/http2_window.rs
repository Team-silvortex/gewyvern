use super::{initial_window::setting, padding_wire::frame, *};

fn data(frames: u32, flow: u64, body: u64, padding: u64) -> Value {
    json!({"frames":frames, "flow_controlled_octets":flow.to_string(),
        "data_octets":body.to_string(), "padding_overhead_octets":padding.to_string()})
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_WINDOW_OUT=new-directory"]
fn stream_credit_resume_interop() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_WINDOW_OUT").unwrap());
    let (report, peer) = exchange(&dir, true, "window", "window-server", "window-client");
    assert_eq!(
        peer,
        json!({"server_updates":[[0,211],[1,17]], "verified_body_bytes":34,
        "connection_only_barrier":true})
    );
    let row = &report["connections"][0];
    assert_eq!(row["server"]["data_accounting"], data(2, 34, 34, 0));
    assert_eq!(row["client"]["data_accounting"], data(1, 0, 0, 0));
    assert_eq!(
        row["server"]["window_updates"],
        json!({"connection":{"frames":1,"increment_octets":"211"},
        "streams":{"frames":1,"increment_octets":"17"}})
    );
    assert_eq!(
        row["client"]["window_updates"],
        json!({"connection":{"frames":1,"increment_octets":"1000"},
        "streams":{"frames":2,"increment_octets":"18"}})
    );
    assert_eq!(row["client"]["events"], json!([]));
    assert_eq!(
        row["server"]["events"],
        json!([{"type":"end_stream","frame":"data","stream_id":1}])
    );
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_DATA_OUT=new-directory"]
fn padded_data_accounting_interop() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_DATA_OUT").unwrap());
    let (report, peer) = exchange(
        &dir,
        true,
        "window-padded",
        "window-server",
        "window-client",
    );
    assert_eq!(peer["data_lengths"], json!([[16, 22], [0, 8], [18, 19]]));
    assert_eq!(peer["verified_body_bytes"], 34);
    assert_eq!(peer["connection_only_barrier"], true);
    let row = &report["connections"][0];
    for (side, frames, expected) in [
        ("server", 3, data(3, 49, 34, 15)),
        ("client", 1, data(1, 21, 17, 4)),
    ] {
        assert_eq!(row[side]["outcome"], "framed");
        assert_eq!(row[side]["data_accounting"], expected);
        assert_eq!(row[side]["padded_frames"]["data"], frames);
    }
    assert_eq!(
        row["server"]["events"],
        json!([{"type":"end_stream","frame":"data","stream_id":1}])
    );
    assert_eq!(row["client"]["events"], json!([]));
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_EMPTY_END_OUT=new-directory"]
fn empty_end_stream_with_zero_response_credit() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_EMPTY_END_OUT").unwrap());
    let (report, client) = exchange(
        &dir,
        true,
        "stream-flow",
        "empty-end-server",
        "empty-end-client",
    );
    assert_eq!(
        multistream::server_oracle(&dir)["attempts"],
        json!([
            ["sent", 1, [65535, 16, 16], 65519],
            ["refused", 1, [65519, 0, 0], 65519],
            ["sent", 1, [65519, 0, 0], 65519]
        ])
    );
    assert_eq!(
        delivery(&client),
        json!({"data":[[1,16,16,false],[1,0,0,true]],"ended":[1],"acks":["consumed","finished"]})
    );

    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    for side in ["server", "client"] {
        assert_eq!(row[side]["outcome"], "framed");
        assert!(row[side].get("window_updates").is_none());
    }
    assert_eq!(
        row["client"]["events"],
        json!([setting(65535, 0), setting(16, 16 - 65535)])
    );
    assert!(row["client"].get("data_accounting").is_none());
    assert_response_data(row, &client, data(2, 16, 16, 0));
}

pub(super) fn delivery(peer: &Value) -> Value {
    json!({"data":peer["data"], "ended":peer["ended"], "acks":peer["acks"]})
}

pub(super) fn assert_attempts(sender: &Value, receiver: &Value, expected_refusals: Value) {
    let mut refused = vec![];
    let mut accepted = vec![];
    for write in sender["attempts"].as_array().unwrap() {
        let before = &write[2];
        match write[0].as_str().unwrap() {
            "refused" => {
                assert_eq!(before[0], write[3]);
                refused.push(json!([write[1], before[2]]));
            }
            "sent" => {
                let cost = before[0].as_u64().unwrap() - write[3].as_u64().unwrap();
                accepted.push(json!([write[1], cost]));
            }
            other => panic!("unexpected send outcome: {other}"),
        }
    }
    assert_eq!(json!(refused), expected_refusals);
    let received: Vec<_> = receiver["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| json!([frame[0], frame[2]]))
        .collect();
    assert_eq!(accepted, received);
}

pub(super) fn data_event(frame: &Value) -> Value {
    json!({"type":"data","stream_id":frame[0],"data_octets":frame[1],
        "flow_controlled_octets":frame[2],"end_stream":frame[3]})
}

pub(super) fn assert_response_data(row: &Value, client: &Value, totals: Value) {
    let mut expected = vec![setting(65535, 0)];
    for frame in client["data"].as_array().unwrap() {
        expected.push(data_event(frame));
    }
    assert_eq!(row["server"]["events"], json!(expected));
    assert_eq!(row["server"]["data_accounting"], totals);
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_PAD_CREDIT_OUT=new-directory"]
fn padding_only_data_requires_exact_credit() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_PAD_CREDIT_OUT").unwrap());
    let (report, client) = exchange(
        &dir,
        true,
        "stream-flow",
        "pad-credit-server",
        "pad-credit-client",
    );
    assert_eq!(
        multistream::server_oracle(&dir)["attempts"],
        json!([
            ["refused", 1, [65535, 0, 0], 65535],
            ["sent", 1, [65535, 1, 1], 65534],
            ["refused", 1, [65534, 255, 255], 65534],
            ["sent", 1, [65534, 256, 256], 65278]
        ])
    );
    assert_eq!(
        delivery(&client),
        json!({"data":[[1,0,1,false],[1,0,256,true]],"ended":[1],"acks":["finished"]})
    );
    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    for side in ["client", "server"] {
        assert_eq!(row[side]["outcome"], "framed");
    }
    let grant = |n| json!({"type":"window_update","stream_id":1,"increment_octets":n});
    assert_eq!(
        row["client"]["events"],
        json!([
            setting(65535, 0),
            setting(0, -65535),
            grant(1),
            grant(255),
            grant(1)
        ])
    );
    assert_eq!(
        row["client"]["window_updates"],
        json!({"streams":{"frames":3,"increment_octets":"257"}})
    );
    assert!(row["client"].get("data_accounting").is_none());
    assert!(row["server"].get("window_updates").is_none());
    assert_eq!(row["server"]["padded_frames"]["data"], 2);
    assert_response_data(row, &client, data(2, 257, 0, 257));
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_PAD_CONN_OUT=new-directory"]
fn stream_grant_cannot_pay_for_connection_padding() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_PAD_CONN_OUT").unwrap());
    let (report, client) = exchange(
        &dir,
        true,
        "stream-flow",
        "pad-conn-server",
        "pad-conn-client",
    );
    assert_eq!(
        multistream::server_oracle(&dir)["attempts"],
        json!([
            ["sent", 1, [65535, 70000, 65535], 49151],
            ["sent", 1, [49151, 53616, 49151], 32767],
            ["sent", 1, [32767, 37232, 32767], 16383],
            ["sent", 1, [16383, 20848, 16383], 255],
            ["refused", 1, [255, 4720, 255], 255],
            ["refused", 1, [255, 4737, 255], 255],
            ["sent", 1, [256, 4737, 256], 0]
        ])
    );
    assert_eq!(
        delivery(&client),
        json!({"data":[[1,16384,16384,false],[1,16384,16384,false],
        [1,16384,16384,false],[1,16128,16128,false],[1,0,256,true]],"ended":[1],"acks":["finished"]})
    );
    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    for side in ["client", "server"] {
        assert_eq!(row[side]["outcome"], "framed");
    }
    assert_eq!(
        row["client"]["events"],
        json!([
            setting(65535,0),setting(70000,4465),
            {"type":"window_update","stream_id":1,"increment_octets":17},
            {"type":"window_update","stream_id":0,"increment_octets":1}
        ])
    );
    assert_eq!(
        row["client"]["window_updates"],
        json!({"streams":{"frames":1,"increment_octets":"17"},
        "connection":{"frames":1,"increment_octets":"1"}})
    );
    assert!(row["client"].get("data_accounting").is_none());
    assert!(row["server"].get("window_updates").is_none());
    assert_eq!(row["server"]["padded_frames"]["data"], 1);
    assert_response_data(row, &client, data(5, 65536, 65280, 256));
}

pub(super) fn cases() -> Vec<WireCase> {
    let settings = frame(4, 0, 0, &[]);
    let update = |id, delta: u32| frame(8, 0, id, &delta.to_be_bytes());
    let one = update(0, 0x8000_0001);
    let wire = |tail: &[u8]| [settings.as_slice(), one.as_slice(), tail].concat();
    let end = frame(0, 1, 1, &update(0, 123));
    let mut many = update(0, 1).repeat(24);
    for id in [1, 3, 5] {
        many.extend(update(id, 0x7fff_ffff));
    }
    many.extend(end);
    let mut padded = [
        settings.clone(),
        frame(0, 0, 1, &[]).repeat(25),
        frame(0, 8, 1, &[0, 11]),
    ]
    .concat();
    let mut padding = [0; 256];
    padding[0] = 255;
    padded.extend(frame(0, 9, 1, &padding));
    vec![
        (
            padded,
            "framed",
            json!([{"type":"end_stream","frame":"data","stream_id":1}]),
            json!({"padded_frames":{"headers":0,"data":2},"data_accounting":data(27,258,1,257)}),
        ),
        (
            [
                settings.clone(),
                frame(0, 0, 1, &[9]),
                frame(0, 8, 1, &[1, 0])[..10].to_vec(),
            ]
            .concat(),
            "partial_frame",
            json!([]),
            json!({}),
        ),
        (
            wire(&many),
            "framed",
            json!([{"type":"end_stream","frame":"data","stream_id":1}]),
            json!({"data_accounting":data(1,13,13,0),"window_updates":{"connection":{"frames":25,"increment_octets":"25"},
                "streams":{"frames":3,"increment_octets":"6442450941"}}}),
        ),
        (wire(&update(0, 0)), "malformed_frame", json!([]), json!({})),
        (
            wire(&update(1, 0x8000_0000)),
            "malformed_frame",
            json!([]),
            json!({}),
        ),
        (
            wire(&frame(8, 0, 1, &[0, 1, 1])),
            "malformed_frame",
            json!([]),
            json!({}),
        ),
        (
            wire(&one[..one.len() - 1]),
            "partial_frame",
            json!([]),
            json!({}),
        ),
    ]
}
