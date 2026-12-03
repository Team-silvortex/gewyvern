use super::{initial_window::setting, *};

fn data(len: &Value, end: bool) -> Value {
    json!({"type":"data","stream_id":1,"data_octets":len,"flow_controlled_octets":len,"end_stream":end})
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_HALFCLOSE_OUT=new-directory"]
fn response_ends_while_upload_remains_blocked() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_HALFCLOSE_OUT").unwrap());
    let (report, client) = exchange(
        &dir,
        true,
        "stream-flow",
        "halfclose-server",
        "halfclose-client",
    );
    let server = multistream::server_oracle(&dir);
    assert_eq!(
        server,
        json!({"upload":[24,1],"download_windows":{
        "own_shrink":16,"after_first":4,"peer_grow":12,"response_ended":0},"final_connection":65511})
    );
    assert_eq!(
        client,
        json!({"download":[12,12],"upload_refused_at":[-14,-14],
        "upload_windows":{"after_first":8,"after_grant":1},"final_connection":65510})
    );
    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    let upload = &server["upload"];
    let download = &client["download"];
    assert_eq!(
        row["client"]["events"],
        json!([
            setting(65535, 0),
            setting(16, 16 - 65535),
            data(&upload[0], false),
            setting(24, 8),
            data(&upload[1], true)
        ])
    );
    assert_eq!(
        row["server"]["events"],
        json!([
            setting(65535,0),setting(32,32-65535),setting(10,-22),data(&download[0],false),data(&download[1],true),
            {"type":"window_update","stream_id":1,"increment_octets":15}
        ])
    );
    assert!(row["client"].get("window_updates").is_none());
    assert_eq!(
        row["server"]["window_updates"],
        json!({"streams":{"frames":1,"increment_octets":"15"}})
    );
    for (side, bytes) in [("client", "25"), ("server", "24")] {
        assert_eq!(row[side]["outcome"], "framed");
        assert_eq!(
            row[side]["data_accounting"],
            json!({"frames":2,"flow_controlled_octets":bytes,
            "data_octets":bytes,"padding_overhead_octets":"0"})
        );
    }
}

#[test]
#[ignore = "Linux root/BPF and python3-h2; GEWY_H2_REQUEST_END_OUT=new-directory"]
fn request_ends_while_response_remains_blocked() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_REQUEST_END_OUT").unwrap());
    let (report, client) = exchange(
        &dir,
        true,
        "stream-flow",
        "request-end-server",
        "request-end-client",
    );
    let server = multistream::server_oracle(&dir);
    assert_eq!(
        server,
        json!({"upload":[16,5],"refused":[0,0],"connection":[65519,65519],
        "grant":7,"final_connection":65512})
    );
    assert_eq!(client, json!({"download":[16,7],"final_connection":65514}));

    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    let upload = &server["upload"];
    let download = &client["download"];
    assert_eq!(
        row["client"]["events"],
        json!([
            setting(65535,0), setting(16,16-65535), data(&upload[0],false), data(&upload[1],true),
            {"type":"window_update","stream_id":1,"increment_octets":7}
        ])
    );
    assert_eq!(
        row["server"]["events"],
        json!([
            setting(65535, 0),
            data(&download[0], false),
            data(&download[1], true)
        ])
    );
    assert_eq!(
        row["client"]["window_updates"],
        json!({"streams":{"frames":1,"increment_octets":"7"}})
    );
    assert!(row["server"].get("window_updates").is_none());
    for (side, bytes) in [("client", "21"), ("server", "23")] {
        assert_eq!(row[side]["outcome"], "framed");
        assert_eq!(
            row[side]["data_accounting"],
            json!({"frames":2,"data_octets":bytes,
            "flow_controlled_octets":bytes,"padding_overhead_octets":"0"})
        );
    }
}
