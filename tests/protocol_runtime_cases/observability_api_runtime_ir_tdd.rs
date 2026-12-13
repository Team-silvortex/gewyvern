//! Prepared client-side facts only. A request identifies intent, not its outcome.
use crate::package_fixture::Entry;
use gewyvern::export::ExportBundle;
use gewyvern::flow::ProgramOperation;
use gewyvern::ledger::PacketDir::{Egress, Ingress};
use gewyvern::protocol_profiles::protocol_entries;

const ERROR: &[u8] = b"HTTP/1.1 503 Unavailable\r\n\r\n";

fn assert_surface(export: &ExportBundle, family: &str, name: &str, shelf: &str) {
    let op = format!("{}_{}", family, name.replace('-', "_"));
    let ir = &export.protocol_ir[0];
    assert_eq!(ir.operation, op);
    assert_eq!(
        export.program_flows[0].operation,
        ProgramOperation::Custom(op)
    );
    assert_eq!(ir.shelf_key.as_deref(), Some(shelf));
    assert_eq!(
        ir.cluster_key.as_deref(),
        Some("web-proxy-request-response")
    );
    assert_eq!(
        ir.semantics_category.as_deref(),
        Some(format!("{family}-{name}-path").as_str())
    );
    assert!(
        export.program_findings.is_empty(),
        "{:?}",
        export.program_findings
    );
    assert!(!format!("{ir:?}").contains("FixtureValue"));
}

#[test]
fn route_methods_and_response_prefix_alone_do_not_identify_any_http_entry() {
    for family in ["graphql", "prometheus", "loki", "jaeger"] {
        for name in protocol_entries(family).unwrap() {
            if name == "agent-thrift" {
                continue;
            }
            let entry = Entry::new(family, &name, 80);
            entry.check(&[], &[], false);
            entry.check(
                &[(Egress, b"GET "), (Egress, b"POST"), (Ingress, b"HTTP")],
                &[],
                false,
            );
            let phases: &[&str] = if name == "rules" {
                &[]
            } else {
                &["receive_http_prefix"]
            };
            entry.check(
                &[(Egress, b"GET /other HTTP/1.1\r\n"), (Ingress, ERROR)],
                phases,
                false,
            );
        }
    }
}

// Replay at both the service port and a shared HTTP port where ports cannot distinguish operations.
fn routes(family: &str, cases: &[(&str, u16, &str, &str, &str)]) {
    let names = protocol_entries(family).unwrap();
    for name in names.iter().filter(|name| *name != "agent-thrift") {
        assert!(cases.iter().any(|(target, ..)| target == name));
        let shared = Entry::new(family, name, 80);
        for &(target, port, request, phase, shelf) in cases {
            let line = format!("{request}?q=FixtureValue HTTP/1.1\r\n");
            let bytes = line.as_bytes();
            if target != name {
                shared.check(&[(Egress, bytes)], &[], false);
                continue;
            }
            let native = Entry::new(family, name, port);
            let expected = if name == "rules" {
                vec![phase]
            } else {
                vec![phase, "receive_http_prefix"]
            };
            let export = native.check(&[(Egress, bytes), (Ingress, ERROR)], &expected, true);
            assert_surface(&export, family, name, shelf);
            native.check(&[(Ingress, bytes)], &[], false);
            native.check(&[(Egress, &bytes[..bytes.len() - 1])], &[], false);
            shared.check(&[(Egress, bytes)], &[phase], true);
            Entry::new(family, name, 443).check(&[(Egress, bytes)], &[], false);
        }
    }
}

#[test]
fn prometheus_distinguishes_reads_writes_and_notifications() {
    routes(
        "prometheus",
        &[
            (
                "scrape",
                9100,
                "GET /metrics",
                "send_scrape",
                "metrics-collection",
            ),
            (
                "remote-write",
                9090,
                "POST /api/v1/write",
                "send_remote_write",
                "metrics-collection",
            ),
            (
                "query",
                9090,
                "GET /api/v1/query",
                "send_query_get",
                "query-api",
            ),
            (
                "query",
                9090,
                "POST /api/v1/query_range",
                "send_query_post",
                "query-api",
            ),
            (
                "alertmanager",
                9093,
                "POST /api/v2/alerts",
                "send_alerts",
                "alerting",
            ),
            (
                "rule-eval",
                9090,
                "GET /api/v1/rules",
                "read_rules",
                "alerting",
            ),
            (
                "rule-eval",
                9090,
                "GET /api/v1/alerts",
                "read_rules",
                "alerting",
            ),
        ],
    );
    Entry::new("prometheus", "remote-write", 9090).check(
        &[(Egress, b"GET /api/v1/write HTTP/1.1\r\n")],
        &[],
        false,
    );
    Entry::new("prometheus", "query", 80).check(
        &[(Egress, b"GET /loki/api/v1/query HTTP/1.1\r\n")],
        &[],
        false,
    );
}

#[test]
fn loki_tail_is_not_a_frame_and_rules_require_the_right_path_depth() {
    routes(
        "loki",
        &[
            (
                "push",
                3100,
                "POST /loki/api/v1/push",
                "send_push_request",
                "log-ingest",
            ),
            (
                "query",
                3100,
                "GET /loki/api/v1/query_range",
                "send_query_get",
                "log-read",
            ),
            (
                "query",
                3100,
                "POST /loki/api/v1/query",
                "send_query_post",
                "log-read",
            ),
            (
                "labels",
                3100,
                "GET /loki/api/v1/label/job/values",
                "send_metadata_query",
                "log-read",
            ),
            (
                "labels",
                3100,
                "GET /loki/api/v1/labels",
                "send_metadata_query",
                "log-read",
            ),
            (
                "labels",
                3100,
                "GET /loki/api/v1/series",
                "send_metadata_query",
                "log-read",
            ),
            (
                "tail",
                3100,
                "GET /loki/api/v1/tail",
                "request_tail",
                "log-read",
            ),
            (
                "rules",
                3100,
                "GET /loki/api/v1/rules",
                "read_rules",
                "ruler",
            ),
            (
                "rules",
                3100,
                "GET /loki/api/v1/rules/team/group",
                "read_rules",
                "ruler",
            ),
            (
                "rules",
                3100,
                "POST /loki/api/v1/rules/team",
                "write_rules",
                "ruler",
            ),
        ],
    );
    let rules = Entry::new("loki", "rules", 3100);
    for path in ["/loki/api/v1/rules", "/loki/api/v1/rules/a/b"] {
        rules.check(
            &[(Egress, format!("POST {path} HTTP/1.1\r\n").as_bytes())],
            &[],
            false,
        );
    }
    Entry::new("loki", "query", 80).check(
        &[(Egress, b"GET /api/v1/query HTTP/1.1\r\n")],
        &[],
        false,
    );
}

#[test]
fn jaeger_differentiates_get_and_post_on_the_same_traces_path() {
    routes(
        "jaeger",
        &[
            (
                "collector",
                14268,
                "POST /api/traces",
                "send_collector_request",
                "trace-ingest",
            ),
            (
                "query",
                16686,
                "GET /api/traces",
                "send_trace_query",
                "trace-read",
            ),
            (
                "query",
                16686,
                "GET /api/traces/0123456789abcdef",
                "send_trace_query",
                "trace-read",
            ),
            (
                "dependencies",
                16686,
                "GET /api/dependencies",
                "read_dependencies",
                "trace-read",
            ),
            (
                "sampling",
                14268,
                "GET /api/sampling",
                "read_sampling_strategy",
                "sampling-control",
            ),
        ],
    );
    let agent = Entry::new("jaeger", "sampling", 5778);
    agent.check(
        &[(Egress, b"GET /sampling HTTP/1.1\r\n")],
        &["read_sampling_strategy"],
        true,
    );
    agent.check(&[(Egress, b"GET /api/sampling HTTP/1.1\r\n")], &[], false);
}

#[test]
fn jaeger_compact_thrift_requires_an_outbound_oneway_emit_batch_header() {
    let agent = Entry::new("jaeger", "agent-thrift", 6831);
    let prefix = b"\x82\x81\x01\x09emitBatch\x1c";
    let export = agent.check_udp(Egress, prefix, Some("send_agent_packet"));
    assert_surface(&export, "jaeger", "agent-thrift", "trace-ingest");
    agent.check_udp(Ingress, prefix, None);
    agent.check_udp(Egress, b"unrelated data", None);
    agent.check_udp(Egress, &prefix[..13], None);
    for (pos, byte) in [(0, 0x80), (1, 0x21), (2, 0x80), (3, 8), (8, b'X'), (13, 0)] {
        let mut wrong = *prefix;
        wrong[pos] = byte;
        agent.check_udp(Egress, &wrong, None);
    }
    Entry::new("jaeger", "agent-thrift", 6832).check_udp(Egress, prefix, None);
}

fn post(body: &str) -> String {
    format!(
        "POST /graphql HTTP/1.1\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn graphql_classifies_the_document_not_the_method_or_a_word_in_variables() {
    let cases = [
        ("query", "send_query_get", "GET /graphql?query=query+FixtureValue%7Buser%7Bid%7D%7D&operationName=FixtureValue HTTP/1.1\r\n".to_owned()),
        ("query", "send_query_post", post(r#"{"query":"{ user { id } }","variables":{"text":"mutation"}}"#)),
        ("mutation", "send_mutation", post(r#"{"query":"mutation FixtureValue { save }","operationName":"FixtureValue"}"#)),
        ("subscription", "send_subscription", post(r#"{"query":"subscription { changed }"}"#)),
    ];
    for name in protocol_entries("graphql").unwrap() {
        let entry = Entry::new("graphql", &name, 4000);
        for (target, phase, line) in &cases {
            if *target != name {
                entry.check(&[(Egress, line.as_bytes())], &[], false);
                continue;
            }
            let export = entry.check(
                &[(Egress, line.as_bytes()), (Ingress, ERROR)],
                &[*phase, "receive_http_prefix"],
                true,
            );
            assert_surface(&export, "graphql", &name, &name);
            let json = export.to_json();
            let invalid = json.replace("\"/graphql\"", "\"/graphql/../x\"");
            assert_ne!(invalid, json);
            assert!(ExportBundle::from_json(&invalid).is_err());
            entry.check(&[(Ingress, line.as_bytes())], &[], false);
            entry.check(&[(Egress, &line.as_bytes()[..line.len() - 1])], &[], false);
        }
    }
}

#[test]
fn graphql_does_not_guess_from_ambiguous_or_incomplete_envelopes() {
    let valid = post(r#"{"query":"query { user }"}"#);
    let bad = [
        "GET /graphql HTTP/1.1\r\nUpgrade: websocket\r\n\r\n".to_owned(),
        "GET /graphql?query=mutation%7Bsave%7D HTTP/1.1\r\n".to_owned(),
        "GET /graphql?query=%7Ba%7D&%71uery=%7Bb%7D HTTP/1.1\r\n".to_owned(),
        post(r#"{"query":"query A { a } mutation B { b }","operationName":"B"}"#),
        post(r#"{"query":"mutation A { a }","operationName":"B"}"#),
        post(r#"{"query":"{a}","query":"mutation { b }"}"#),
        post(r#"{"variables":{"query":"mutation { b }"}}"#),
        post(r#"["mutation { save }", null]"#),
        post(r#"{"query":"mutationOther { b }"}"#),
        post(r#"{"query":"query { a "}"#),
        valid.replace("/graphql", "/other"),
        valid.replace("application/json", "text/plain"),
        valid.replace(
            "Content-Length:",
            "Transfer-Encoding: chunked\r\nContent-Length:",
        ),
        valid.replace("Content-Length:", "Content-Length: 10\r\nContent-Length:"),
        valid.replace("Content-Length:", "Content-Length: 999"),
        post(&format!(
            r#"{{"query":"query {{ a }}","extra":"{}"}}"#,
            "x".repeat(256)
        )),
    ];
    for name in protocol_entries("graphql").unwrap() {
        let entry = Entry::new("graphql", &name, 80);
        for request in &bad {
            entry.check(&[(Egress, request.as_bytes())], &[], false);
        }
        entry.check(
            &[
                (Egress, b"GET /graphql HTTP/1.1\r\n"),
                (Ingress, b"HTTP/1.1 101 Switching Protocols\r\n"),
                (Egress, b"\x81"),
                (Ingress, b"\x81"),
            ],
            &["receive_http_prefix"],
            false,
        );
    }
}
