//! Exercise the real JSON renderers with synthetic map rows. No attach or I/O.
use super::*;
use crate::evidence::Assessment;
use crate::evidence::http2::diagnose;

const BOTH: &str = "ipv4_loopback_client_bidirectional";
const FLOW: &str = "http2_stream_flow";

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../docs/fixtures/http2-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

fn lane(segments: u32, entries: &[(u8, u32, u32)]) -> Flow {
    let mut row = Flow {
        port: 45222,
        segments,
        preface: 1,
        magic: 24,
        count: u8::try_from(entries.len()).unwrap(),
        ..Flow::default()
    };
    for (i, &(tag, stream, detail)) in entries.iter().enumerate() {
        row.tags[i] = tag;
        row.items[i] = Item { stream, detail };
    }
    row
}

fn check(kind: &str, sample: &str, i: usize, pair: (Value, bool)) {
    let scope = if kind == server_spec().kind {
        "ipv4_loopback_client_ingress"
    } else {
        BOTH
    };
    let expected: Value = serde_json::from_str(sample).unwrap();
    let partial = pair.1;
    let raw = tcp_observer::synthetic_report(kind, scope, pair);
    for key in [
        "kind",
        "scope",
        "schema_version",
        "remote_tcp_port",
        "counters",
    ] {
        assert_eq!(raw[key], expected[key], "{kind} {key}");
    }
    assert_eq!(raw["connections"][0], expected["connections"][i]);
    let report = diagnose(&raw.to_string()).unwrap();
    assert_eq!(report.incomplete, Some(partial));
    assert_eq!(
        report.assessment,
        if partial {
            Assessment::Gaps
        } else {
            Assessment::Observed
        }
    );
    assert!(report.exchange_summary.is_none());
    assert_eq!(
        json!(report.observations[0]),
        json!(diagnose(sample).unwrap().observations[i])
    );
}

#[test]
fn server_only_and_bidirectional_resets_roundtrip_in_wire_order() {
    let mut server = lane(4, &[(1, 3, 0), (3, 1, 8), (7, 3, 0)]);
    server.continued = 1;
    server.data_frames = 1;
    server.data_flow_octets = 17;
    check(
        server_spec().kind,
        fixture!("server"),
        0,
        render(82003, server),
    );
    let kind = "http2_stream_directions";
    let mut server = lane(3, &[(0, 3, 0), (7, 3, 0)]);
    server.data_frames = 1;
    server.data_flow_octets = 9;
    let client = lane(2, &[(3, 1, 8)]);
    check(
        kind,
        fixture!("resets"),
        0,
        pair(82004, Some(server), Some(client)),
    );
    let mut server = lane(4, &[(0, 3, 0), (3, 1, 8), (7, 3, 0)]);
    server.data_frames = 1;
    server.data_flow_octets = 9;
    check(
        kind,
        fixture!("resets"),
        1,
        pair(82005, Some(server), Some(lane(1, &[]))),
    );
}

#[test]
fn flow_roundtrips_interleaving_padding_and_two_grant_scopes() {
    let mut server = lane(
        5,
        &[(16, 1, 16), (16, 3, (2 << 16) | 6), (17, 3, 15), (17, 1, 9)],
    );
    server.data_frames = 4;
    server.data_flow_octets = 46;
    server.padded_data = 1;
    server.data_padding_overhead = 2;
    let mut client = lane(5, &[(19, 0, 16), (18, 0, 37), (18, 3, 5), (18, 1, 9)]);
    client.window_frames = [1, 2];
    client.window_octets = [37, 14];
    check(
        FLOW,
        fixture!("flow"),
        0,
        pair_flow(82006, Some(server), Some(client)),
    );
}

#[test]
fn push_roundtrips_the_ack_at_the_promise_before_disable() {
    let mut server = lane(3, &[(5 | (1 << 3), 1, 2), (1, 1, 0)]);
    server.settings_acks = 2;
    let mut client = lane(2, &[(3, 2, 8)]);
    client.settings_frames = 3;
    client.settings_changes = 2 | (1 << 2);
    check(
        "http2_push_settings",
        fixture!("push"),
        0,
        pair_settings(82007, Some(server), Some(client)),
    );
}

#[test]
fn sequence_gap_and_next_socket_keep_independent_evidence() {
    let data = |n| {
        let mut row = lane(2, &[(17, 1, n)]);
        row.data_frames = 1;
        row.data_flow_octets = n.into();
        row
    };
    let mut broken = lane(2, &[]);
    broken.fault = 1;
    broken.last = 25;
    broken.error = (24 << 16) | 13;
    check(
        FLOW,
        fixture!("gaps"),
        0,
        pair_flow(82008, Some(broken), Some(data(13))),
    );
    check(
        FLOW,
        fixture!("gaps"),
        1,
        pair_flow(82009, Some(data(8)), Some(lane(1, &[]))),
    );
}

#[test]
fn renderer_faults_keep_the_other_direction_without_inventing_an_exchange() {
    let reset = || lane(2, &[(3, 1, 8)]);
    let mut invalid = lane(1, &[(16, 1, 7)]);
    invalid.data_frames = 1;
    invalid.data_flow_octets = 6;
    let mut conflict = lane(1, &[]);
    conflict.port += 1;
    let mut faults = vec![
        None,
        Some(invalid),
        Some(conflict),
        Some(lane(1, &[(16, 0, 1)])),
        Some(Flow {
            port: 45222,
            ..Default::default()
        }),
    ];
    for fault in 1..=6 {
        let mut row = lane(1, &[]);
        row.fault = fault;
        faults.push(Some(row));
    }
    for fault in faults {
        let row = pair_flow(20, Some(reset()), fault);
        assert!(row.1);
        let raw = tcp_observer::synthetic_report(FLOW, BOTH, row);
        let r = diagnose(&raw.to_string()).unwrap();
        assert_eq!(r.assessment, Assessment::Gaps);
        assert_eq!(r.gap_connection_indexes, [0]);
        assert_eq!(r.totals.server.resets, 1);
        assert_eq!(r.totals.client.events, 0);
        assert!(r.exchange_summary.is_none());
    }
}
