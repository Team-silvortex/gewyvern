use super::{
    initial_window::setting,
    window::{assert_attempts, data_event, delivery},
    *,
};

fn assert_windows(peer: &Value, expected: &[(&str, u64, i64)]) {
    let samples = peer["windows"].as_object().unwrap();
    assert_eq!(samples.len(), expected.len());
    for &(phase, connection, stream) in expected {
        assert_eq!(
            samples[phase],
            json!({"connection":connection, "streams":[stream],
            "usable":[stream]}),
            "{phase}"
        );
    }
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
        delivery(&server),
        json!({"data":[[1,24,24,false],[1,1,1,true]],"ended":[1],"acks":["uploaded"]})
    );
    assert_eq!(
        delivery(&client),
        json!({"data":[[1,12,12,false],[1,12,12,true]],"ended":[1],"acks":["afterend"]})
    );
    assert_attempts(&client, &server, json!([[1, -14], [1, -14]]));
    assert_attempts(&server, &client, json!([]));
    assert_windows(
        &server,
        &[
            ("own_shrink", 65535, 16),
            ("after_first", 65523, 4),
            ("peer_grow", 65523, 12),
            ("response_ended", 65511, 0),
        ],
    );
    assert_windows(
        &client,
        &[("after_first", 65511, 8), ("after_grant", 65511, 1)],
    );
    assert_eq!(server["final_connection"], 65511);
    assert_eq!(client["final_connection"], 65510);
    assert_eq!(server["grants"], json!([]));
    assert_eq!(client["grants"], json!([[1, 15]]));
    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    let upload = &server["data"];
    let download = &client["data"];
    assert_eq!(
        row["client"]["events"],
        json!([
            setting(65535, 0),
            setting(16, 16 - 65535),
            data_event(&upload[0]),
            setting(24, 8),
            data_event(&upload[1])
        ])
    );
    assert_eq!(
        row["server"]["events"],
        json!([
            setting(65535,0),setting(32,32-65535),setting(10,-22),data_event(&download[0]),data_event(&download[1]),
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
        delivery(&server),
        json!({"data":[[1,16,16,false],[1,5,5,true]],"ended":[1],"acks":["blocked!"]})
    );
    assert_eq!(
        delivery(&client),
        json!({"data":[[1,16,16,false],[1,7,7,true]],"ended":[1],"acks":["received"]})
    );
    assert_attempts(&client, &server, json!([]));
    assert_attempts(&server, &client, json!([[1, 0], [1, 0]]));
    assert_windows(
        &server,
        &[
            ("before_end", 65519, 0),
            ("after_end", 65519, 0),
            ("after_grant", 65519, 7),
        ],
    );
    assert_eq!(server["final_connection"], 65512);
    assert_eq!(client["final_connection"], 65514);
    assert_eq!(server["grants"], json!([[1, 7]]));
    assert_eq!(client["grants"], json!([]));

    assert_eq!(report["kind"], "http2_stream_flow");
    let row = &report["connections"][0];
    let upload = &server["data"];
    let download = &client["data"];
    assert_eq!(
        row["client"]["events"],
        json!([
            setting(65535,0), setting(16,16-65535), data_event(&upload[0]), data_event(&upload[1]),
            {"type":"window_update","stream_id":1,"increment_octets":7}
        ])
    );
    assert_eq!(
        row["server"]["events"],
        json!([
            setting(65535, 0),
            data_event(&download[0]),
            data_event(&download[1])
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
