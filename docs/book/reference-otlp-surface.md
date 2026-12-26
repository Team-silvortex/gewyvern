# Reference: OpenTelemetry OTLP Protocol Surface

Use this page when telemetry traffic should be interpreted as export intent
rather than only generic gRPC or HTTP request/response traffic.

Default entry: `traces`

Protocol aliases: `otlp`, `opentelemetry`, `otel`, `otlp-traces`,
`otlp_traces`, `otel-traces`, `otlp-metrics`, `otlp_metrics`,
`otel-metrics`, `otlp-logs`, `otlp_logs`, `otel-logs`,
`otlp-partial-success`, `otlp_partial_success`, `otel-partial`,
`otlp-error`, `otlp-export-error`, `otlp_export_error`, `otel-error`

## What This Shelf Covers

The [offline checks](../protocol-capability-map.md#rpc-and-stream-evidence)
cover a plaintext [OTLP/HTTP](https://opentelemetry.io/docs/specs/otlp/) subset on TCP 4318 or 80.

- `traces`, `metrics` and `logs` require an aligned HTTP/1 POST request line
  for `/v1/traces`, `/v1/metrics` or `/v1/logs` within 128 bytes.
- `partial-success` requires an HTTP 200 JSON response with `partialSuccess`
  and a positive `rejectedSpans`, `rejectedDataPoints` or `rejectedLogRecords`
  matching the requested signal. A warning with zero rejected items is not
  a drop. This deliberately narrower entry does not cover warning-only replies.
- `export-error` requires an HTTP 4xx or 5xx status line after an export.
  The status alone cannot identify the component that sent it.

Response entries require a single outstanding request followed by the next
inbound sample on the same connection. JSON requires a complete unencoded,
length-delimited body within a 512-byte response sample. No TCP reassembly,
pipelining, protobuf, OTLP/gRPC or delivery confirmation.

For a **separate offline CLI** that checks HTTP and gRPC associations,
see [saved OTLP evidence](../otlp-evidence.md). It requires independent
export markers and does not change the packet predicates on this page.

## OTLP Surface Map

### Signal Export

- [docs/book/reference-otlp-signal-export-surface.md](reference-otlp-signal-export-surface.md)
  Trace, metric, and log export flows.

Typical entries:

- `traces`
- `metrics`
- `logs`

### Collector Response

- [docs/book/reference-otlp-collector-response-surface.md](reference-otlp-collector-response-surface.md)
  Partial-success and rejected export responses.

Typical entries:

- `partial-success`
- `export-error`

## Reading Order

1. [docs/book/reference-protocol-surface.md](reference-protocol-surface.md)
2. [docs/book/reference-otlp-surface.md](reference-otlp-surface.md)
3. one narrower OTLP subpage
4. [docs/book/reference-ir-lowering.md](reference-ir-lowering.md)
