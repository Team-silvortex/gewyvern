use crate::package_fixture::Entry;
use gewyvern::export::ExportBundle;
use gewyvern::flow::ProgramOperation;
use gewyvern::ledger::PacketDir::{Egress, Ingress};
use gewyvern::protocol_profiles::protocol_entries;

const RESPONSE: &[u8] = b"HTTP/1.1 503 Unavailable\r\n\r\n";

#[test]
fn routing_tls_methods_and_responses_do_not_identify_operations() {
    for (family, port) in [("etcd", 2379), ("consul", 8500), ("elasticsearch", 9200)] {
        for name in protocol_entries(family).unwrap() {
            let entry = Entry::new(family, &name, port);
            entry.check(&[], &[], false);
            entry.check(&[(Egress, &[0x16]), (Ingress, &[0x17])], &[], false);
            entry.check(
                &[
                    (Egress, b"GET "),
                    (Egress, b"POST"),
                    (Egress, b"PUT "),
                    (Ingress, b"HTTP"),
                ],
                &[],
                false,
            );
            let prefix: &[&str] = if family == "etcd" && name == "health" {
                &[]
            } else {
                &["receive_http_prefix"]
            };
            entry.check(
                &[
                    (Egress, b"GET /unrelated HTTP/1.1\r\n"),
                    (Ingress, RESPONSE),
                ],
                prefix,
                false,
            );
        }
    }
}

fn check_routes(family: &str, port: u16, routes: &[(&str, &str, &str, &str)]) {
    let names = protocol_entries(family).unwrap();
    for name in &names {
        assert!(routes.iter().any(|(entry, ..)| entry == name));
        let entry = Entry::new(family, name, port);
        for &(target, request, phase, shelf) in routes {
            let line = format!("{request}?q=fixture-only HTTP/1.1\r\n");
            if target != name {
                entry.check(&[(Egress, line.as_bytes())], &[], false);
                continue;
            }
            entry.check(&[(Ingress, line.as_bytes())], &[], false);
            let expected = if family == "etcd" && name == "health" {
                vec![phase]
            } else {
                vec![phase, "receive_http_prefix"]
            };
            let export = entry.check(
                &[(Egress, line.as_bytes()), (Ingress, RESPONSE)],
                &expected,
                true,
            );
            let operation = format!("{family}_{name}");
            assert_eq!(
                export.program_flows[0].operation,
                ProgramOperation::Custom(operation.clone())
            );
            let ir = &export.protocol_ir[0];
            assert_eq!(ir.operation, operation);
            assert_eq!(ir.shelf_key.as_deref(), Some(shelf));
            assert_eq!(ir.cluster_key.as_deref(), Some("database-query-session"));
            assert_eq!(
                ir.semantics_category.as_deref(),
                Some(format!("{family}-{name}-path").as_str())
            );
            assert!(!format!("{ir:?}").contains("fixture-only"));
            assert!(
                export.program_findings.is_empty(),
                "{:?}",
                export.program_findings
            );
        }
    }
}

#[test]
fn etcd_gateway_requests_are_distinct_and_watch_does_not_imply_an_event() {
    check_routes(
        "etcd",
        2379,
        &[
            ("health", "GET /health", "send_health", "cluster-health"),
            (
                "health",
                "POST /v3/maintenance/status",
                "send_status",
                "cluster-health",
            ),
            ("range", "POST /v3/kv/range", "send_range", "kv"),
            ("put", "POST /v3/kv/put", "send_put", "kv"),
            ("watch", "POST /v3/watch", "open_watch", "stream-lifecycle"),
            (
                "lease",
                "POST /v3/lease/grant",
                "send_lease",
                "stream-lifecycle",
            ),
            (
                "lease",
                "POST /v3/lease/keepalive",
                "send_lease",
                "stream-lifecycle",
            ),
            (
                "lease",
                "POST /v3/lease/revoke",
                "send_lease",
                "stream-lifecycle",
            ),
            (
                "lease",
                "POST /v3/lease/timetolive",
                "send_lease",
                "stream-lifecycle",
            ),
        ],
    );
    for name in ["range", "watch"] {
        Entry::new("etcd", name, 443).check(&[(Egress, &[0x16]), (Ingress, &[0x17])], &[], false);
    }
    Entry::new("etcd", "health", 80).check(&[(Egress, b"GET /health HTTP/1.1\r\n")], &[], false);
}

#[test]
fn consul_discovery_does_not_match_state_or_other_health_routes() {
    check_routes(
        "consul",
        8500,
        &[
            (
                "health",
                "GET /v1/health/checks/app",
                "send_health_query",
                "discovery-health",
            ),
            (
                "catalog",
                "GET /v1/catalog/services",
                "send_catalog_query",
                "discovery-health",
            ),
            (
                "catalog",
                "GET /v1/catalog/service/app",
                "send_catalog_query",
                "discovery-health",
            ),
            (
                "service",
                "GET /v1/health/service/app",
                "send_service_query",
                "discovery-health",
            ),
            (
                "service",
                "GET /v1/agent/services",
                "send_service_query",
                "discovery-health",
            ),
            (
                "kv",
                "GET /v1/kv/team/config",
                "send_kv_get",
                "state-session",
            ),
            ("kv", "PUT /v1/kv/config", "send_kv_put", "state-session"),
            (
                "session",
                "PUT /v1/session/create",
                "send_session_mutation",
                "state-session",
            ),
            (
                "session",
                "PUT /v1/session/renew/example",
                "send_session_mutation",
                "state-session",
            ),
        ],
    );
    let kv = Entry::new("consul", "kv", 80);
    for path in [
        "/v1/kv",
        "/v1/kv/",
        "/v1/kv//item",
        "/v1/kv/a/../b",
        "/v1/kv/a%2Fb",
    ] {
        kv.check(
            &[(Egress, format!("GET {path} HTTP/1.1\r\n").as_bytes())],
            &[],
            false,
        );
    }
    let export = kv.check(
        &[(Egress, b"GET /v1/kv/fixture-key HTTP/1.0\r\n")],
        &["send_kv_get"],
        true,
    );
    assert!(!format!("{:?}", export.protocol_ir).contains("fixture-key"));
    assert!(
        !export
            .program_findings
            .iter()
            .any(|finding| finding.phase.as_deref() == Some("send_kv_put"))
    );
}

#[test]
fn elasticsearch_distinguishes_search_health_index_and_bulk() {
    check_routes(
        "elasticsearch",
        9200,
        &[
            (
                "health",
                "GET /_cluster/health",
                "send_health",
                "cluster-health",
            ),
            (
                "health",
                "GET /_cluster/health/items",
                "send_health",
                "cluster-health",
            ),
            ("search", "GET /_search", "send_search_get", "query"),
            ("search", "POST /items/_search", "send_search_post", "query"),
            ("index", "PUT /items/_doc/42", "send_index_put", "mutation"),
            ("index", "POST /items/_doc", "send_index_post", "mutation"),
            ("bulk", "POST /_bulk", "send_bulk", "mutation"),
            ("bulk", "PUT /items/_bulk", "send_bulk", "mutation"),
        ],
    );
    let request = b"GET /items/_search HTTP/1.1\r\n";
    Entry::new("elasticsearch", "search", 8500).check(&[(Egress, request)], &[], false);
    Entry::new("elasticsearch", "index", 9200).check(
        &[(Egress, b"PUT /items/_doc HTTP/1.1\r\n")],
        &[],
        false,
    );
}

#[test]
fn only_the_first_complete_request_line_within_the_sample_counts() {
    let entry = Entry::new("elasticsearch", "search", 80);
    for invalid in [
        "GET /_search HTTP/1.1\r",
        "GET /_search HTTP/1.1\n",
        "GET /_search HTTP/2\r\n",
        "PUT /_search HTTP/1.1\r\n",
        "GET /_searching HTTP/1.1\r\n",
        "GET /_search#x HTTP/1.1\r\n",
        "GET /a/b/_search HTTP/1.1\r\n",
        "GET /?q=/_search HTTP/1.1\r\n",
        "POST /other HTTP/1.1\r\n\r\nGET /_search HTTP/1.1\r\n",
    ] {
        entry.check(&[(Egress, invalid.as_bytes())], &[], false);
    }
    entry.check(
        &[(Egress, b"GET /_sea"), (Egress, b"rch HTTP/1.1\r\n")],
        &[],
        false,
    );
    for len in [128, 129] {
        let padding = "a".repeat(len - "GET /_search?q= HTTP/1.1\r\n".len());
        let line = format!("GET /_search?q={padding} HTTP/1.1\r\n");
        let phases: &[&str] = if len == 128 {
            &["send_search_get"]
        } else {
            &[]
        };
        entry.check(&[(Egress, line.as_bytes())], phases, len == 128);
    }
}

#[test]
fn replay_rejects_invalid_request_patterns() {
    let export = Entry::new("etcd", "range", 2379).check(
        &[(Egress, b"POST /v3/kv/range HTTP/1.1\r\n")],
        &["send_range"],
        true,
    );
    let json = export.to_json();
    for (from, to) in [
        ("\"/v3/kv/range\"", "\"/v3/**/range\""),
        ("\"POST\"", "\"post\""),
        ("\"/v3/kv/range\"", "\"/v3/kv/range\",\"extra\":0"),
    ] {
        let invalid = json.replace(from, to);
        assert_ne!(invalid, json);
        assert!(ExportBundle::from_json(&invalid).is_err());
    }
}
