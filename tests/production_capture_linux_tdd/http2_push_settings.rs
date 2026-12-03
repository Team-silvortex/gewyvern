use super::{padding_wire::frame, *};

#[test]
#[ignore = "Linux root/BPF, Node and python3-h2; GEWY_H2_SETTINGS_OUT=new-directory"]
fn negotiation_interop_and_boundaries() {
    let dir = PathBuf::from(std::env::var_os("GEWY_H2_SETTINGS_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    let (report, peer) = exchange(
        &dir.join("interop"),
        true,
        "push-settings",
        "push-server",
        "push-client",
    );
    assert_eq!(peer["confirmed_push"], json!([1, 0, 0, 1]));
    assert_eq!(peer["promises"], json!([[1, 2], [1, 4]]));
    let row = &report["connections"][0];
    let diag = &row["push_settings"];
    let values: Vec<_> = diag["client_frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["enable_push"])
        .collect();
    assert_eq!(json!(values), json!([true, false, null, true]));
    assert_eq!(diag["acks_received"], 4);
    assert_eq!(diag["pending_frames"], 0);
    assert_eq!(row["server"]["continued_header_blocks"], 1);
    assert_eq!(
        diag["promises"],
        json!([
            {"parent_stream_id":1,"promised_stream_id":2,"acknowledged_round":4,"evidence":"acknowledged_enabled"},
            {"parent_stream_id":1,"promised_stream_id":4,"acknowledged_round":4,"evidence":"acknowledged_enabled"}
        ])
    );
    wire(&dir.join("wire"));
}

fn wire(dir: &Path) {
    let magic = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
    let settings = |payload: &[u8]| frame(4, 0, 0, payload);
    let empty = settings(&[]);
    let ack = frame(4, 1, 0, &[]);
    let change = |v| settings(&[0, 2, 0, 0, 0, v]);
    let p = |v| frame(5, 4, 1, &[0, 0, 0, v]);
    let outbound = |frames: Vec<Vec<u8>>| [magic.as_slice(), &frames.concat()].concat();
    // An unknown identifier with an arbitrary value and two ENABLE_PUSH entries in one round.
    let disable = settings(&[1, 2, 255, 255, 255, 255, 0, 2, 0, 0, 0, 1, 0, 2, 0, 0, 0, 0]);
    let client = outbound(vec![disable, ack.clone(), empty.clone(), change(1)]);
    let server = [
        empty.clone(),
        p(2),
        ack.clone(),
        p(4),
        ack.clone(),
        p(6),
        ack.clone(),
        p(8),
    ]
    .concat();
    let simple = outbound(vec![empty.clone()]);
    let mut truncated = outbound(vec![change(0)]);
    truncated.pop();
    let sixteen = outbound(vec![empty.clone(); 16]);
    let cases = [
        (client, server, "framed", "framed", "framed"),
        (
            simple.clone(),
            [empty.clone(), ack.clone(), ack.clone()].concat(),
            "framed",
            "framed",
            "unmatched_ack",
        ),
        (
            outbound(vec![settings(&[0, 2, 0, 0, 1, 0, 0, 2, 0, 0, 0, 0])]),
            empty.clone(),
            "malformed_frame",
            "framed",
            "unavailable",
        ),
        (
            simple.clone(),
            change(1),
            "framed",
            "malformed_frame",
            "unavailable",
        ),
        (
            truncated,
            empty.clone(),
            "partial_frame",
            "framed",
            "unavailable",
        ),
        (
            outbound(vec![empty.clone(); 17]),
            empty.clone(),
            "limit_reached",
            "framed",
            "unavailable",
        ),
        (
            sixteen.clone(),
            [change(0), vec![ack.clone(); 16].concat(), p(2)].concat(),
            "framed",
            "framed",
            "framed",
        ),
        (
            sixteen,
            [empty.clone(), vec![ack; 17].concat()].concat(),
            "framed",
            "limit_reached",
            "unavailable",
        ),
    ];
    let wires: Vec<_> = cases
        .iter()
        .map(|(c, s, ..)| (c.as_slice(), s.as_slice()))
        .collect();
    let rows = client_wire::observe(dir, "--push-settings", &wires);
    for (row, (_, _, c, s, status)) in rows.iter().zip(&cases) {
        assert_eq!(row["client"]["outcome"], *c);
        assert_eq!(row["server"]["outcome"], *s);
        assert_eq!(row["push_settings"]["status"], *status);
        if *status != "framed" {
            assert!(row["push_settings"].get("promises").is_none());
        }
    }
    let diag = &rows[0]["push_settings"];
    assert_eq!(
        diag["client_frames"],
        json!([{"round":1,"enable_push":false},{"round":2,"enable_push":null},{"round":3,"enable_push":true}])
    );
    assert_eq!(
        diag["promises"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["evidence"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "default_enabled",
            "acknowledged_disabled",
            "acknowledged_disabled",
            "acknowledged_enabled"
        ]
    );
    assert_eq!(
        rows[6]["push_settings"]["promises"][0]["acknowledged_round"],
        16
    );
}
