use super::common::summary;
use crate::protocol_profiles::ProtocolEntrySemanticsSummary;

pub(super) fn otlp_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "traces" => summary(
            "otlp-traces-export-path",
            "OTLP/HTTP trace export endpoint request",
            Some("POST /v1/traces"),
            None,
            None,
            Some("telemetry_protocol_entry"),
        ),
        "metrics" => summary(
            "otlp-metrics-export-path",
            "OTLP/HTTP metrics export endpoint request",
            Some("POST /v1/metrics"),
            None,
            None,
            Some("telemetry_protocol_entry"),
        ),
        "logs" => summary(
            "otlp-logs-export-path",
            "OTLP/HTTP log export endpoint request",
            Some("POST /v1/logs"),
            None,
            None,
            Some("telemetry_protocol_entry"),
        ),
        "partial-success" => summary(
            "otlp-partial-success-path",
            "OTLP/HTTP export followed by a positive rejection count for the same signal",
            Some("HTTP 200 with JSON partialSuccess and rejected items"),
            Some("collector_partial_accept"),
            Some("telemetry_dropped_by_collector"),
            Some("telemetry_protocol_response"),
        ),
        "export-error" => summary(
            "otlp-export-error-path",
            "OTLP/HTTP export followed by an HTTP error; the responding component is unknown",
            Some("HTTP 4xx or 5xx status"),
            Some("collector_rejected"),
            Some("telemetry_export_failed"),
            Some("telemetry_protocol_response"),
        ),
        _ => None,
    }
}

pub(super) fn prometheus_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "scrape" => summary(
            "prometheus-scrape-path",
            "Prometheus scrape request against an exporter or service metrics endpoint",
            Some("GET /metrics"),
            None,
            None,
            Some("metrics_protocol_entry"),
        ),
        "remote-write" => summary(
            "prometheus-remote-write-path",
            "Prometheus remote-write endpoint request, not evidence of an accepted batch",
            Some("POST /api/v1/write"),
            None,
            None,
            Some("metrics_protocol_entry"),
        ),
        "query" => summary(
            "prometheus-query-path",
            "Prometheus HTTP API query or range query where PromQL shape and response status matter",
            Some("GET/POST /api/v1/query or /api/v1/query_range"),
            None,
            None,
            Some("metrics_query_protocol_entry"),
        ),
        "alertmanager" => summary(
            "prometheus-alertmanager-path",
            "Alertmanager alert submission request, not notification delivery",
            Some("POST /api/v2/alerts"),
            None,
            None,
            Some("metrics_alert_protocol_entry"),
        ),
        "rule-eval" => summary(
            "prometheus-rule-eval-path",
            "Prometheus rule or alert state API request used to debug evaluation posture",
            Some("GET /api/v1/rules or /api/v1/alerts"),
            None,
            None,
            Some("metrics_alert_protocol_entry"),
        ),
        _ => None,
    }
}

pub(super) fn loki_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "push" => summary(
            "loki-push-path",
            "Loki push endpoint request, not confirmation of log ingestion",
            Some("POST /loki/api/v1/push"),
            None,
            None,
            Some("log_protocol_entry"),
        ),
        "query" => summary(
            "loki-query-path",
            "Loki LogQL query or range query where selector shape and response status matter",
            Some("GET/POST /loki/api/v1/query or /loki/api/v1/query_range"),
            None,
            None,
            Some("log_query_protocol_entry"),
        ),
        "tail" => summary(
            "loki-tail-path",
            "Request for a Loki tail stream, not a confirmed upgrade or log frame",
            Some("GET /loki/api/v1/tail"),
            None,
            None,
            Some("log_stream_protocol_entry"),
        ),
        "labels" => summary(
            "loki-labels-path",
            "Loki label, label-values, or series metadata request used to debug stream selection",
            Some(
                "GET /loki/api/v1/labels, /loki/api/v1/label/{name}/values or /loki/api/v1/series",
            ),
            None,
            None,
            Some("log_metadata_protocol_entry"),
        ),
        "rules" => summary(
            "loki-rules-path",
            "Loki ruler API request used to inspect or mutate log-derived alerting rules",
            Some("GET /loki/api/v1/rules or GET/POST /loki/api/v1/rules/{namespace}"),
            None,
            None,
            Some("log_alert_protocol_entry"),
        ),
        _ => None,
    }
}

pub(super) fn jaeger_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "collector" => summary(
            "jaeger-collector-path",
            "Jaeger collector HTTP request, not confirmation of accepted spans",
            Some("POST /api/traces"),
            None,
            None,
            Some("trace_protocol_entry"),
        ),
        "agent-thrift" => summary(
            "jaeger-agent-thrift-path",
            "Compact Thrift emitBatch header candidate with a one-byte sequence ID",
            Some("UDP 6831 compact Thrift oneway emitBatch prefix"),
            None,
            None,
            Some("trace_agent_protocol_entry"),
        ),
        "query" => summary(
            "jaeger-query-path",
            "Jaeger query API request used to search or fetch trace details",
            Some("GET /api/traces"),
            None,
            None,
            Some("trace_query_protocol_entry"),
        ),
        "sampling" => summary(
            "jaeger-sampling-path",
            "Jaeger sampling strategy request used by clients or agents before span emission",
            Some("GET /api/sampling or GET /sampling"),
            None,
            None,
            Some("trace_control_protocol_entry"),
        ),
        "dependencies" => summary(
            "jaeger-dependencies-path",
            "Jaeger dependencies API request used to inspect service graph relationships",
            Some("GET /api/dependencies"),
            None,
            None,
            Some("trace_query_protocol_entry"),
        ),
        _ => None,
    }
}

pub(super) fn syslog_entry_semantics(entry: &str) -> Option<ProtocolEntrySemanticsSummary> {
    match entry {
        "udp" => summary(
            "syslog-udp-message-path",
            "Syslog datagram emitted toward a collector, relay, or network appliance log sink",
            Some("<PRI> message over UDP/514"),
            None,
            None,
            Some("log_protocol_entry"),
        ),
        "tcp" => summary(
            "syslog-tcp-message-path",
            "Syslog stream frame emitted over TCP where delivery ordering and reconnect behavior matter",
            Some("<PRI> message over TCP/514"),
            None,
            None,
            Some("log_stream_protocol_entry"),
        ),
        "tls" => summary(
            "syslog-tls-transport-path",
            "TLS-protected syslog transport bootstrap before encrypted log payloads are available",
            Some("TLS ClientHello on TCP/6514"),
            None,
            None,
            Some("log_transport_protocol_entry"),
        ),
        _ => None,
    }
}
