//! Aligned plaintext fixtures, not encrypted wire capture.
use crate::package_fixture::{EXPORT_CONTEXT, Entry};
use crate::support::{http3_stream_fact, route_fact, sock_lineage_fact, udp_quic_meta_fact};
use gewyvern::export::ExportBundle;
use gewyvern::ledger::{
    FactKind,
    PacketDir::{Egress, Ingress},
    QuicFrameType,
};
use std::time::{Duration, SystemTime};

const TRACE: &[u8] = b"POST /v1/traces HTTP/1.1\r\n";
const ERROR: &[u8] = b"HTTP/1.1 503 Unavailable\r\n";

#[test]
fn otlp_distinguishes_all_three_signal_paths_without_decoding_payloads() {
    for name in ["traces", "logs", "metrics"] {
        let entry = Entry::new("otlp", name, 4318);
        entry.check(&[], &[], false);
        for other in ["traces", "logs", "metrics"] {
            let line = format!("POST /v1/{other}?test=1 HTTP/1.1\r\n");
            if other == name {
                let export = entry.check(
                    &[(Egress, line.as_bytes())],
                    &[&format!("send_{name}_export")],
                    true,
                );
                let ir = &export.protocol_ir[0];
                assert_eq!(ir.operation, format!("otlp_{name}_export"));
                assert_eq!(ir.shelf_key.as_deref(), Some("signal-export"));
                assert_eq!(
                    ir.semantics_category.as_deref(),
                    Some(format!("otlp-{name}-export-path").as_str())
                );
            } else {
                entry.check(&[(Egress, line.as_bytes())], &[], false);
            }
        }
        for bad in [
            "GET /v1/traces HTTP/1.1\r\n",
            "POST /v1/logs-old HTTP/1.1\r\n",
            "POST /v1/metrics HTTP/1.1\r",
        ] {
            entry.check(&[(Egress, bad.as_bytes())], &[], false);
        }
        entry.check(&[(Ingress, TRACE)], &[], false);
        Entry::new("otlp", name, 4317).check(&[(Egress, TRACE)], &[], false);
    }
}

fn json_reply(json: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{json}",
        json.len()
    )
}

#[test]
fn otlp_partial_success_needs_a_positive_rejection_for_the_requested_signal() {
    let entry = Entry::new("otlp", "partial-success", 4318);
    let phases = &["send_export", "receive_partial_rejection"];
    for (signal, field) in [
        ("traces", "rejectedSpans"),
        ("metrics", "rejectedDataPoints"),
        ("logs", "rejectedLogRecords"),
    ] {
        let request = format!("POST /v1/{signal} HTTP/1.1\r\n");
        let reply = json_reply(&format!(
            r#"{{"partialSuccess":{{"{field}":"2","errorMessage":"[Example]"}}}}"#
        ));
        let export = entry.check(
            &[(Egress, request.as_bytes()), (Ingress, reply.as_bytes())],
            phases,
            true,
        );
        assert!(!format!("{:?}", export.protocol_ir).contains("Example"));
        entry.check(
            &[(Ingress, reply.as_bytes())],
            &["receive_partial_rejection"],
            false,
        );
        entry.check(
            &[(Egress, TRACE), (Ingress, reply.as_bytes())],
            phases,
            signal == "traces",
        );
        entry.check(
            &[
                (Egress, TRACE),
                (Ingress, &reply.as_bytes()[..reply.len() - 1]),
            ],
            &["send_export"],
            false,
        );
    }
    for json in [
        r#"{}"#,
        r#"{"partialSuccess":{}}"#,
        r#"{"partialSuccess":{"rejectedSpans":"0","errorMessage":"warning"}}"#,
        r#"{"partialSuccess":{"rejectedSpans":-1}}"#,
        r#"{"partialSuccess":{"rejectedSpans":1,"rejectedLogRecords":2}}"#,
        r#"{"partialSuccess":{"rejectedSpans":"1","rejectedSpans":"2"}}"#,
        r#"{"partialSuccess":["1",null,null,""]}"#,
        r#"{"message":"rejectedSpans"}"#,
    ] {
        entry.check(
            &[(Egress, TRACE), (Ingress, json_reply(json).as_bytes())],
            &["send_export"],
            false,
        );
    }
}

#[test]
fn otlp_error_is_not_a_status_from_an_unrelated_or_completed_exchange() {
    let entry = Entry::new("otlp", "export-error", 4318);
    let phases = &["send_export", "receive_error_status"];
    let export = entry.check(&[(Egress, TRACE), (Ingress, ERROR)], phases, true);
    let ir = &export.protocol_ir[0];
    assert_eq!(ir.operation, "otlp_export_error");
    assert_eq!(ir.shelf_key.as_deref(), Some("collector-response"));
    assert_eq!(
        ir.semantics_category.as_deref(),
        Some("otlp-export-error-path")
    );
    entry.check(
        &[(Ingress, ERROR), (Egress, TRACE)],
        &["receive_error_status", "send_export"],
        false,
    );
    entry.check(
        &[
            (Egress, TRACE),
            (Ingress, b"HTTP/1.1 200 OK\r\n"),
            (Ingress, ERROR),
        ],
        phases,
        false,
    );
    entry.check(
        &[
            (Egress, TRACE),
            (Egress, b"GET /other HTTP/1.1\r\n"),
            (Ingress, ERROR),
        ],
        phases,
        false,
    );
    entry.check(
        &[(Egress, TRACE), (Egress, TRACE), (Ingress, ERROR)],
        &["send_export", "send_export", "receive_error_status"],
        false,
    );
    for invalid in [
        b"HTTP/1.1 200 OK\r\n".as_slice(),
        b"HTTP/1.1 5000 no\r\n",
        b"HTTP/1.1 404 Not Found",
    ] {
        entry.check(
            &[(Egress, TRACE), (Ingress, invalid)],
            &["send_export"],
            false,
        );
    }
}

fn h2(stream: u32, ty: u8, flags: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0, 0, u8::try_from(payload.len()).unwrap(), ty, flags];
    bytes.extend(stream.to_be_bytes());
    bytes.extend(payload);
    bytes
}

fn headers(stream: u32) -> Vec<u8> {
    h2(
        stream,
        1,
        4,
        b"\x83\x87\x01\x01x\x04\x06/svc/m\x0f\x10\x10application/grpc\x00\x02te\x08trailers",
    )
}

const MESSAGE: &[u8] = b"\0\0\0\0\x02\x08\x01";
const STATUS: &[u8] = b"\0\x0bgrpc-status\x010";

#[test]
fn grpc_call_and_stream_do_not_mix_interleaved_stream_ids() {
    let header = headers(1);
    let send = h2(1, 0, 0, MESSAGE);
    let reply = h2(1, 0, 0, MESSAGE);
    let other = h2(3, 0, 0, MESSAGE);
    let one = [
        (Egress, header.as_slice()),
        (Egress, send.as_slice()),
        (Ingress, reply.as_slice()),
    ];
    let phases = &["send_headers", "send_message", "receive_message"];
    let call = Entry::new("grpc", "call", 50051);
    let stream = Entry::new("grpc", "stream", 50051);
    let export = call.check(&one, phases, true);
    assert_eq!(
        export.protocol_ir[0].semantics_category.as_deref(),
        Some("rpc-call-path")
    );
    stream.check(&one, phases, false);
    call.check(&one[..2], &phases[..2], false);
    call.check(&[one[0], one[1], (Ingress, &other)], phases, false);
    call.check(
        &[one[1], one[0], one[2]],
        &["send_message", "send_headers", "receive_message"],
        false,
    );
    let two = h2(1, 0, 0, &MESSAGE.repeat(2));
    let batch = [one[0], one[1], (Ingress, two.as_slice())];
    call.check(&batch, phases, false);
    stream.check(&batch, phases, true);
    let repeated = &[
        "send_headers",
        "send_message",
        "receive_message",
        "receive_message",
    ];
    stream.check(
        &[one[0], one[1], one[2], (Ingress, &other)],
        repeated,
        false,
    );
    stream.check(&[one[0], one[1], one[2], one[2]], repeated, true);
    for bad in [
        h2(1, 1, 4, b"\x83\x87"),
        headers(0),
        headers(2),
        h2(1, 0, 0, b"\x02\0\0\0\0"),
        h2(1, 0, 0, b"\0\0\0\0\x02a"),
        h2(1, 0, 0, b""),
        h2(1, 0, 8, MESSAGE),
    ] {
        call.check(&[(Egress, &bad)], &[], false);
    }
    call.check(&[(Egress, &header[..header.len() - 1])], &[], false);
    Entry::new("grpc", "call", 80).check(&one, &[], false);
}

#[test]
fn grpc_status_needs_literal_trailers_on_the_matching_request_stream() {
    let entry = Entry::new("grpc", "status", 4317);
    let header = headers(3);
    let phases = &["send_headers", "receive_status"];
    for code in *b"07" {
        let mut trailer = STATUS.to_vec();
        *trailer.last_mut().unwrap() = code;
        let export = entry.check(
            &[(Egress, &header), (Ingress, &h2(3, 1, 5, &trailer))],
            phases,
            true,
        );
        let json = export.to_json();
        let invalid = json.replace("\"grpc_status\"", "\"unknown_frame\"");
        assert_ne!(invalid, json);
        assert!(ExportBundle::from_json(&invalid).is_err());
    }
    entry.check(
        &[(Egress, &header), (Ingress, &h2(1, 1, 5, STATUS))],
        phases,
        false,
    );
    for wrong in [
        h2(3, 1, 4, STATUS),
        h2(3, 1, 5, b"\x88"),
        h2(3, 1, 5, b"\0\x0bgrpc-status\x0217"),
        h2(3, 1, 5, &STATUS.repeat(2)),
        h2(3, 1, 5, b"\0\x01x\x0bgrpc-status"),
    ] {
        entry.check(
            &[(Egress, &header), (Ingress, &wrong)],
            &["send_headers"],
            false,
        );
    }
}

#[test]
fn http3_needs_static_headers_on_the_same_request_stream_in_order() {
    for name in ["request", "server", "close", "server-close"] {
        let entry = Entry::new("http3", name, 443);
        let server = name.starts_with("server");
        let (local, remote, request, reply) = if server {
            (Some(443), Some(45000), Ingress, Egress)
        } else {
            (Some(45000), Some(443), Egress, Ingress)
        };
        for case in [
            "aligned",
            "different",
            "reverse",
            "bare",
            "truncated",
            "dynamic",
            "unidirectional",
            "early_close",
            "bad_response",
        ] {
            let mut session = entry.start();
            session.ingest(sock_lineage_fact(1, 42, 8000, "client"));
            session.ingest(route_fact(2, 42, 17));
            let stream = if case == "unidirectional" { 2 } else { 0 };
            let mut req = http3_stream_fact(3, 42, request, local, remote, stream, true);
            let mut resp = http3_stream_fact(
                4,
                42,
                reply,
                local,
                remote,
                if case == "different" { 4 } else { stream },
                false,
            );
            let mut close = udp_quic_meta_fact(
                5,
                42,
                reply,
                local,
                remote,
                false,
                None,
                vec![QuicFrameType::ConnectionClose],
            );
            if let FactKind::QuicMeta(q) = &mut req.kind {
                match case {
                    "bare" => q.payload_bytes.clear(),
                    "dynamic" => {
                        q.payload_bytes.insert(5, 1);
                    }
                    "truncated" => {
                        q.payload_bytes.remove(&12);
                    }
                    _ => (),
                }
            }
            if case == "bad_response"
                && let FactKind::QuicMeta(q) = &mut resp.kind
            {
                q.payload_bytes.insert(7, 0xff);
            }
            if case == "reverse" {
                std::mem::swap(&mut req.kind, &mut resp.kind);
            }
            if case == "early_close" {
                std::mem::swap(&mut req.kind, &mut close.kind);
            }
            session.ingest(req);
            session.ingest(resp);
            session.ingest(close);
            session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(100));
            let export = session.into_export_bundle_with_context(&EXPORT_CONTEXT);
            // A peer can close after a request even if no response was seen.
            let expected = case == "aligned"
                || (name == "close" && matches!(case, "different" | "reverse" | "bad_response"));
            assert_eq!(
                export.protocol_ir.len(),
                usize::from(expected),
                "{name}/{case}"
            );
            if expected {
                assert_eq!(export.protocol_ir[0].entry, name);
            }
            let replay = ExportBundle::from_json(&export.to_json()).unwrap();
            assert_eq!(replay.protocol_ir, export.protocol_ir);
            assert_eq!(replay.reason_profile, export.reason_profile);
        }
    }
}
