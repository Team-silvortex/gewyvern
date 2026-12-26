//! The Linux archives contain selected measurements, not raw reports.
//! Compare only recorded columns. Envelopes and any cross-lane order below
//! are synthetic and must never be inferred by feeding an archive to the CLI.
use super::*;

macro_rules! archive {
    ($name:literal) => {{
        let raw = include_str!(concat!(
            "../../docs/fixtures/gewyvern_http2_",
            $name,
            "_linux_x86_64_20261203.json"
        ));
        assert!(diagnose(raw).is_err());
        fixture(raw)
    }};
}

#[test]
fn real_multistream_measurements_match_the_independent_lanes_not_an_inferred_transcript() {
    let a = archive!("multistream");
    let p = &a["real_peers"];
    let r = diagnose(FLOW).unwrap();
    assert!(r.exchange_summary.is_none());
    let row = &r.observations[0];
    let mut data = Vec::new();
    let mut grants = Vec::new();
    let mut ends = Vec::new();
    for e in &row.server.as_ref().unwrap().events {
        if let gewyvern::evidence::http2::Frame::Data {
            stream_id,
            data_octets,
            flow_controlled_octets,
            end_stream,
        } = e
        {
            data.push(json!([stream_id, data_octets, flow_controlled_octets]));
            if *end_stream {
                ends.push(*stream_id);
            }
        }
    }
    for e in &row.client.as_ref().unwrap().events {
        if let gewyvern::evidence::http2::Frame::WindowUpdate {
            stream_id,
            increment_octets,
        } = e
        {
            grants.push(json!([stream_id, increment_octets]));
        }
    }
    assert_eq!(json!(data), p["receiver_data_stream_id_body_flow_octets"]);
    assert_eq!(json!(grants), p["client_grants_stream_id_and_increment"]);
    assert_eq!(json!(ends), p["end_stream_order"]);
}

#[test]
fn connection_window_trace_preserves_receiver_lengths_and_the_two_grant_scopes() {
    let a = archive!("connection_window");
    let p = &a["peer_and_cli_agreement"];
    let r = diagnose(CONNECTION).unwrap();
    let e = json!(&r.observations[0])["events"]
        .as_array()
        .unwrap()
        .clone();
    let series = |kind, field: &str| {
        Value::Array(
            e.iter()
                .map(|v| &v["frame"])
                .filter(|f| f["type"] == kind)
                .map(|f| json!([f["stream_id"], f[field]]))
                .collect(),
        )
    };
    assert_eq!(
        series("data", "flow_controlled_octets"),
        p["data_in_server_wire_order_stream_id_length"]
    );
    assert_eq!(
        series("window_update", "increment_octets"),
        p["grants_in_client_wire_order_stream_id_increment"]
    );
    assert_eq!(
        json!(&r.totals.server.data)["flow_controlled_octets"],
        p["flow_controlled_octets"]
    );
    assert_eq!(r.totals.server.data.frames, p["data_frames"]);
}

#[test]
fn settings_only_regrowth_preserves_offsets_and_does_not_give_a_new_stream_old_debt() {
    let a = archive!("settings_regrow");
    let p = &a["peer_and_cli_agreement"];
    let sizes = &p["client_initial_window_and_signed_delta"];
    let lengths = &p["data_stream_id_and_flow_octets"];
    let setting = |n: usize| {
        json!({"from":"client","frame":{"type":"settings_initial_window_size",
        "initial_window_octets":sizes[n][0],"delta_octets":sizes[n][1]}})
    };
    let mut events = vec![setting(0), setting(1)];
    let start = |events: &mut Vec<Value>, id| {
        events.push(json!({"from":"client","frame":{"type":"request_headers","stream_id":id,"end_stream":true}}));
        events.push(json!({"from":"server","frame":{"type":"response_headers","stream_id":id,"status":200,"end_stream":false}}));
    };
    let data = |n: usize| {
        json!({"from":"server","frame":{"type":"data","stream_id":lengths[n][0],
        "flow_controlled_octets":lengths[n][1],"data_octets":lengths[n][1],"end_stream":n>=3}})
    };
    start(&mut events, 1);
    start(&mut events, 3);
    events.extend([data(0), setting(2), data(1), setting(3)]);
    start(&mut events, 5);
    events.extend([data(2), setting(4), setting(5), data(3), data(4), data(5)]);
    let doc = changed(ORDERED, "/connections/0/events", json!(events));
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.totals.client.initial_window_settings, 6);
    assert_eq!(r.totals.client.stream_grants.frames, 0);
    assert_eq!(r.totals.client.connection_grants.frames, 0);
    let e = r.observations[0].events.as_ref().unwrap();
    for (j, balance) in [(6, 8), (8, 3), (12, 21), (15, 0), (16, 0), (17, 0)] {
        assert_eq!(
            e[j].modeled_credit_after.as_ref().unwrap().stream_octets,
            Some(balance)
        );
    }
    assert_eq!(r.exchange_summary.unwrap().complete, 3);
    assert_eq!(
        json!(r.totals.server.data)["flow_controlled_octets"],
        p["flow_controlled_octets"]
    );
}

#[test]
fn reset_location_matches_both_node_peer_cases_but_not_a_tcp_abort() {
    let a = archive!("client_resets");
    let r = diagnose(RESETS).unwrap();
    for (i, case) in ["client_initiated", "server_initiated"].iter().enumerate() {
        let p = &a["real_node_http2"][case];
        let row = &r.observations[i];
        for (direction, key) in [
            (&row.server, "server_events"),
            (&row.client, "client_events"),
        ] {
            let labels = direction
                .as_ref()
                .unwrap()
                .events
                .iter()
                .map(|frame| {
                    use gewyvern::evidence::http2::Frame;
                    match frame {
                        Frame::EndStream { frame, stream_id } => {
                            format!("end_stream:{frame}:{stream_id}")
                        }
                        Frame::RstStream {
                            stream_id,
                            error_code,
                        } => format!("rst_stream:{stream_id}:{error_code}"),
                        Frame::Goaway {
                            last_stream_id,
                            error_code,
                        } => format!("goaway:{last_stream_id}:{error_code}"),
                        other => panic!("unexpected event: {other:?}"),
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(json!(labels), p[key]);
        }
    }
    let abort = archive!("abort_reuse");
    let (between, partial) = (&abort["between"], &abort["partial"]);
    let mut doc = fixture(FLOW);
    let data = &between["old_response_data_octets_and_end"][0];
    doc["connections"][0]["server"] = json!({
        "outcome":between["old_response_outcome"],"payload_segments":1,
        "events":[{"type":"data","stream_id":1,"data_octets":data[0],
            "flow_controlled_octets":data[0],"end_stream":data[1]}],
        "data_accounting":{"frames":1,"data_octets":data[0].to_string(),
            "flow_controlled_octets":data[0].to_string(),"padding_overhead_octets":"0"}
    });
    doc["connections"][0]["client"] = json!({"outcome":"framed","payload_segments":1,"events":[]});
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(
        (r.totals.server.resets, r.totals.server.end_streams),
        (0, 0)
    );
    doc["incomplete"] = partial["incomplete"].clone();
    doc["connections"][0]["server"] = json!({
        "outcome":partial["old_response_outcome"],"payload_segments":2,"events":partial["old_response_events"]
    });
    let r = read(&doc);
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(
        (r.totals.server.resets, r.totals.server.data.frames),
        (0, 0)
    );
}
