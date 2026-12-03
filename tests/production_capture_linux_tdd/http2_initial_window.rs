use super::{padding_wire::frame, *};

pub(super) fn setting(size: u32, delta: i64) -> Value {
    json!({"type":"settings_initial_window_size","initial_window_octets":size,"delta_octets":delta})
}

fn assert_resize_attempts(sender: &Value, receiver: &Value) {
    let mut refused = vec![];
    let mut accepted = vec![];
    for write in sender["attempts"].as_array().unwrap() {
        let before = &write[2];
        match write[0].as_str().unwrap() {
            "refused" => {
                assert_eq!(write[1], 1);
                assert_eq!(before[0], write[3]);
                refused.push(&before[2]);
            }
            "sent" => {
                let cost = before[0].as_u64().unwrap() - write[3].as_u64().unwrap();
                accepted.push(json!([write[1], cost]));
            }
            other => panic!("unexpected send outcome: {other}"),
        }
    }
    assert_eq!(json!(refused), json!([-14, -1, 0]));
    let received: Vec<_> = receiver["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| json!([frame[0], frame[2]]))
        .collect();
    assert_eq!(accepted, received);
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_INITIAL_OUT=new-directory"]
fn shrink_active_stream_below_zero() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_INITIAL_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    let path = dir.join("interop");
    let (report, receiver) = exchange(
        &path,
        true,
        "stream-flow",
        "initial-server",
        "initial-client",
    );
    let sender = multistream::server_oracle(&path);
    assert_eq!(
        sender["windows"],
        json!({"opened":[65535,32,32],"before_shrink":[65511,8,32],"10":[65511,-14,10],
        "spent_3":[65504,-14,3],"grant_13":[65504,-1,3],"grant_14":[65504,0,3],"grant_15":[65504,1,3]})
    );
    assert_eq!(sender["grants"], json!([[1, 13], [1, 1], [1, 1]]));
    assert_eq!(sender["sizes"], json!([65535, 32, 10]));
    assert_eq!(sender["final_connection"], 65500);
    assert_eq!(
        receiver,
        json!({"data":[[1,24,24,false],[3,7,7,false],[1,1,1,true],[3,3,3,true]],
            "ended":[1,3],"acks":["all-done"]})
    );
    assert_resize_attempts(&sender, &receiver);
    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    let update = |n| json!({"type":"window_update","stream_id":1,"increment_octets":n});
    assert_eq!(
        row["client"]["events"],
        json!([
            setting(65535, 0),
            setting(32, 32 - 65535),
            setting(10, -22),
            update(13),
            update(1),
            update(1)
        ])
    );
    assert_eq!(
        row["client"]["window_updates"],
        json!({"streams":{"frames":3,"increment_octets":"15"}})
    );
    window::assert_response_data(
        row,
        &receiver,
        json!({"frames":4,"flow_controlled_octets":"35",
        "data_octets":"35","padding_overhead_octets":"0"}),
    );
    wire(&dir.join("wire"));
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_REGROW_OUT=new-directory"]
fn settings_alone_restore_old_streams_and_initialize_a_new_one() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_REGROW_OUT").unwrap());
    let (report, receiver) = exchange(&dir, true, "stream-flow", "regrow-server", "regrow-client");
    let sender = multistream::server_oracle(&dir);
    assert_eq!(
        sender["windows"],
        json!({
            "opened":[65535,32,32], "before_shrink":[65511,8,32], "10":[65511,-14,10], "spent_3":[65504,-14,3],
            "23":[65504,-1,16], "open_5":[65504,-1,16,23], "spent_5":[65502,-1,16,21],
            "24":[65502,0,17,22], "25":[65502,1,18,23]
        })
    );
    assert_eq!(sender["final_connection"], 65460);
    assert_eq!(sender["grants"], json!([]));
    assert_eq!(sender["sizes"], json!([65535, 32, 10, 23, 24, 25]));
    assert_eq!(
        receiver,
        json!({"data":[[1,24,24,false],[3,7,7,false],[5,2,2,false],[1,1,1,true],
            [3,18,18,true],[5,23,23,true]],"ended":[1,3,5],"acks":["all-done"]})
    );
    assert_resize_attempts(&sender, &receiver);

    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    for side in ["client", "server"] {
        assert_eq!(row[side]["outcome"], "framed");
        assert!(row[side].get("window_updates").is_none());
    }
    assert_eq!(
        row["client"]["events"],
        json!([
            setting(65535, 0),
            setting(32, -65503),
            setting(10, -22),
            setting(23, 13),
            setting(24, 1),
            setting(25, 1)
        ])
    );
    window::assert_response_data(
        row,
        &receiver,
        json!({"frames":6,"flow_controlled_octets":"75",
        "data_octets":"75","padding_overhead_octets":"0"}),
    );
}

fn wire(dir: &Path) {
    let param = |id: u16, value: u32| [id.to_be_bytes().as_slice(), &value.to_be_bytes()].concat();
    let preface = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
    let outbound = |frames: &[u8]| [preface.as_slice(), frames].concat();
    let settings = |params: &[u8]| frame(4, 0, 0, params);
    let peer = settings(&param(4, 9));
    let mixed = settings(
        &[
            param(4, 0),
            param(0x104, u32::MAX),
            param(4, 0x7fff_ffff),
            param(4, 0),
        ]
        .concat(),
    );
    let complete = outbound(&[mixed.clone(), frame(4, 1, 0, &[])].concat());
    // Even a fully read window parameter is untrusted if its SETTINGS frame is truncated.
    let cut = outbound(&mixed[..mixed.len() - 1]);
    let invalid = outbound(&settings(&[param(4, 1), param(4, 0x8000_0000)].concat()));
    let limit = outbound(&settings(&param(4, 7).repeat(25)));
    let rows = client_wire::observe(
        dir,
        "--stream-flow",
        &[
            (&complete, &peer),
            (&cut, &peer),
            (&invalid, &peer),
            (&limit, &peer),
        ],
    );
    for (row, outcome) in rows.iter().zip([
        "framed",
        "partial_frame",
        "malformed_frame",
        "limit_reached",
    ]) {
        assert_eq!(row["server"]["events"], json!([setting(9, 9 - 65535)]));
        assert_eq!(row["client"]["outcome"], outcome);
        assert!(row["client"].get("window_updates").is_none());
        assert_eq!(
            row["client"]["events"],
            if outcome == "framed" {
                json!([
                    setting(0, -65535),
                    setting(0x7fff_ffff, 2147483647),
                    setting(0, -2147483647)
                ])
            } else {
                json!([])
            }
        );
    }
}
