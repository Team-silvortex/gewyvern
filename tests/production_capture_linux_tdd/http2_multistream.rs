use super::{padding_wire::frame, *};

pub(super) fn server_oracle(dir: &Path) -> Value {
    let output = fs::read_to_string(dir.join("port")).unwrap();
    serde_json::from_str(output.lines().nth(1).expect("missing sender oracle")).unwrap()
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_CONN_OUT=new-directory"]
fn connection_credit_blocks_both_open_streams() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_CONN_OUT").unwrap());
    let (report, receiver) = exchange(&dir, true, "stream-flow", "conn-server", "conn-client");
    let sender = server_oracle(&dir);
    assert_eq!(
        sender["windows"],
        json!({
            "exhausted":{"connection":0,"streams":[32767,32768],"usable":[0,0]},
            "stream_only":{"connection":0,"streams":[32786,32768],"usable":[0,0]},
            "connection_grant":{"connection":13,"streams":[32786,32768],"usable":[13,13]}
        })
    );
    assert_eq!(sender["rejected"], json!([1, 3]));
    assert_eq!(sender["grants"], json!([[1, 19], [0, 13]]));
    assert_eq!(
        receiver["data"],
        json!([
            [1, 16384],
            [3, 16384],
            [1, 16384],
            [3, 16383],
            [1, 5],
            [3, 8]
        ])
    );
    assert_eq!(receiver["ended"], json!([1, 3]));
    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    let mut updates: Vec<_> = sender["grants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| json!({"type":"window_update","stream_id":g[0],"increment_octets":g[1]}))
        .collect();
    updates.insert(0, initial_window::setting(65535, 0));
    assert_eq!(row["client"]["events"], json!(updates));
    let mut data: Vec<_> = receiver["data"].as_array().unwrap().iter().enumerate().map(|(i, f)|
        json!({"type":"data","stream_id":f[0],"data_octets":f[1],"flow_controlled_octets":f[1],"end_stream":i>=4})).collect();
    data.insert(0, initial_window::setting(65535, 0));
    assert_eq!(row["server"]["events"], json!(data));
    assert_eq!(
        row["server"]["data_accounting"],
        json!({"frames":6,"data_octets":"65548",
        "flow_controlled_octets":"65548","padding_overhead_octets":"0"})
    );
    assert_eq!(
        row["client"]["window_updates"],
        json!({"connection":{"frames":1,"increment_octets":"13"},
        "streams":{"frames":1,"increment_octets":"19"}})
    );
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_MULTI_OUT=new-directory"]
fn one_stream_stalls_while_its_sibling_finishes() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_MULTI_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    for mode in ["aggregate", "stream-flow"] {
        let path = dir.join(mode);
        let (report, peer) = exchange(&path, true, mode, "multi-server", "multi-client");
        let server = server_oracle(&path);
        assert_eq!(
            server,
            json!({"windows":[[0,16],[0,15]],"grants":[[0,37],[3,5],[1,9]]})
        );
        assert_eq!(
            peer,
            json!({"data":[[1,16,16],[3,4,6],[3,15,15],[1,9,9]],"ended":[3,1]})
        );
        let row = &report["connections"][0];
        assert_eq!(
            row["server"]["data_accounting"],
            json!({"frames":4,"data_octets":"44",
            "flow_controlled_octets":"46","padding_overhead_octets":"2"})
        );
        assert_eq!(
            row["client"]["window_updates"],
            json!({"connection":{"frames":1,"increment_octets":"37"},
            "streams":{"frames":2,"increment_octets":"14"}})
        );
        if mode == "stream-flow" {
            assert_eq!(report["kind"], "http2_stream_flow");
            let data = |id, body, flow, end| {
                json!({"type":"data","stream_id":id,"data_octets":body,
                "flow_controlled_octets":flow,"end_stream":end})
            };
            assert_eq!(
                row["server"]["events"],
                json!([
                    initial_window::setting(65535, 0),
                    data(1, 16, 16, false),
                    data(3, 4, 6, false),
                    data(3, 15, 15, true),
                    data(1, 9, 9, true)
                ])
            );
            let update = |id, increment| json!({"type":"window_update","stream_id":id,"increment_octets":increment});
            assert_eq!(
                row["client"]["events"],
                json!([
                    initial_window::setting(65535, 0),
                    initial_window::setting(16, 16 - 65535),
                    update(0, 37),
                    update(3, 5),
                    update(1, 9)
                ])
            );
        } else {
            assert_eq!(report["kind"], "http2_stream_directions");
            assert_eq!(row["client"]["events"], json!([]));
            assert_eq!(
                row["server"]["events"],
                json!([{"type":"end_stream","frame":"data","stream_id":3},
                {"type":"end_stream","frame":"data","stream_id":1}])
            );
        }
    }
    wire(&dir.join("wire"));
}

fn wire(dir: &Path) {
    let settings = frame(4, 0, 0, &[]);
    let grant = frame(8, 0, 0, &[0x80, 0, 0, 9]);
    let server = [settings.clone(), grant.clone()].concat();
    let prefix = [b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n".as_slice(), &settings].concat();
    let empty = frame(0, 1, 3, &[]);
    let full = [prefix, grant.repeat(23), empty].concat();
    let over = [full.clone(), grant.clone()].concat();
    let cut = [full.clone(), grant[..12].to_vec()].concat();
    let rows = client_wire::observe(
        dir,
        "--stream-flow",
        &[(&full, &server), (&over, &server), (&cut, &server)],
    );
    for (row, outcome) in rows
        .iter()
        .zip(["framed", "limit_reached", "partial_frame"])
    {
        assert_eq!(
            row["server"]["events"],
            json!([{"type":"window_update","stream_id":0,"increment_octets":9}])
        );
        assert_eq!(row["client"]["outcome"], outcome);
        let events = row["client"]["events"].as_array().unwrap();
        if outcome == "framed" {
            assert_eq!(events.len(), 24);
            assert_eq!(
                events[23],
                json!({"type":"data","stream_id":3,"data_octets":0,
                "flow_controlled_octets":0,"end_stream":true})
            );
        } else {
            assert!(events.is_empty());
            assert!(row["client"].get("window_updates").is_none());
        }
    }
}
