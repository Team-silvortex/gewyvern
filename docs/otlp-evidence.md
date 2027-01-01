# Diagnose Saved OTLP Exports

Available since Gewyvern 2.9.2.

**Which export was acknowledged, and how much was rejected?** A successful
transport does not answer either question. Compare matching request and
response observations without sending telemetry or starting a collector.

## Try It

From a checkout with the reader built:

```sh
gewyvern evidence otlp --report docs/fixtures/otlp-evidence-grpc-synthetic.json
gewyvern evidence otlp --report docs/fixtures/otlp-evidence-http-synthetic.json --json
gewyvern evidence otlp --report docs/fixtures/otlp-evidence-http2-synthetic.json
```

In the [gRPC sample](fixtures/otlp-evidence-grpc-synthetic.json), **5**
requests have HTTP 200, **4** have `grpc-status: 0`, but only **2** have
full export success. In `exchange_summary.requests`:

| Index | Connection / stream | Result |
| ---: | --- | --- |
| 0 | 0 / 1 | Of 10 spans, 8 accepted and 2 rejected. The response message starts at event 7 and finishes at event 12. The terminal code arrives at 13. |
| 1 | 0 / 3 | All 7 log records accepted. Its response finishes first. |
| 2 | 0 / 5 | HTTP 200 with gRPC 14. The export failed; the number stored or dropped is unknown. |
| 3 | 1 / 1 | All 5 spans accepted, with a warning. A new connection can reuse stream 1. |
| 4 | 1 / 3 | All 6 data points explicitly rejected despite successful transport. |

Check `http_200_grpc_error_indexes` for **[2]** and
`transport_success_with_rejections` for **[0, 4]**. Both point into
`exchange_summary.requests`, not into the supplied marker lists. To find
the original event, use `link.request_at` or `response.at`. For gRPC,
`link.request_index` also indexes `transport.exchange_summary.requests`
and the underlying HTTP/2 request list.

## Evidence And Verdicts

Use the [OTLP specification](https://opentelemetry.io/docs/specs/otlp/)
and [response schema](https://github.com/open-telemetry/opentelemetry-proto/blob/main/opentelemetry/proto/collector/trace/v1/trace_service.proto)
to distinguish a successful response, a warning and a positive rejection
count. The names below describe **this reader's** evidence categories.

| Observed for one export | `outcome` |
| --- | --- |
| Successful transport and a matched export response with no rejections | `full_success`. Includes an empty response, an empty partial-success object and a zero-count warning. |
| Positive rejection count below the known sent count | `partial_rejection`. Accepted = sent minus rejected. |
| Positive rejection count equal to the sent count | `all_rejected`. The receiver reported rejecting every item. |
| Positive rejection count, sent count unknown | `rejections_observed`. No guess about partial versus total rejection. |
| Completed HTTP 4xx/5xx or explicit nonzero gRPC status | `failure`. No inferred accepted or rejected count. A contradictory gRPC zero with non-200 HTTP status is unresolved. |
| Missing receipt, reset before a terminal response, incomplete upload, unexpected status, ambiguous association or non-unary success | `unknown`. Inspect `link.delivery`, `issue`, `unlinked` and the transport report. |

The HTTP 200 counter counts observed final headers. `grpc_ok` counts
linked zero statuses. If an active stream ID is reused, the raw zero may
still appear in `link.grpc_status`, but the ambiguous call contributes
neither a gRPC OK nor a completed export. Transport success
requires a **completed** HTTP 200 response, plus explicit status zero for
gRPC. A gRPC success receipt additionally requires one complete request
message and one complete response message. The upload must already have
ended when the HTTP/2 response ends or the gRPC response message completes.
Later upload bytes cannot justify the receipt, even if they precede the
gRPC status. A zero-length message has a prefix; a trailers-only OK
has no response message. A reset after a
completed exchange cannot replace its terminal code.

In the [early receipt example](fixtures/otlp-evidence-grpc-early-synthetic.json)
the response message completes at event 3, the upload at 4 and the OK
trailers at 5. Transport succeeds but the receipt is unlinked
(`incomplete_upload`). The three spans have unknown acceptance, not
three successes or three losses. The CLI returns **3**.

Only the observed peer's acknowledgement is measured. No downstream
persistence, eventual delivery, exporter retry behavior or loss cause is
inferred. Repeated attempts are distinct requests, not distinct telemetry
items. A failure is not a measurement of how many items the peer dropped.

## Compare Client Completions

In this checkout, compare Export **attempts** over the same window using
an `otlp_exchange_trace`. Either flag works alone. Plain HTTP, HTTP/2 or
gRPC inputs lack export markers and reject either flag (exit **2**).

```sh
gewyvern evidence otlp --report docs/fixtures/otlp-evidence-grpc-synthetic.json --client-completed 5 --client-rejected-exports 2
gewyvern evidence otlp --report docs/fixtures/otlp-evidence-http-gaps-synthetic.json --client-completed 1 --client-rejected-exports 1 --json
gewyvern evidence otlp --report docs/fixtures/otlp-evidence-grpc-early-synthetic.json --client-completed 0 --client-rejected-exports 0
```

- **Five completions, two with rejections (exit 0).** The gRPC sample has
  four linked receipts and one explicit call failure. `completion_check`
  counts all five. `export_rejection_check` counts the partial and total
  rejection once each, not the items. A warning and a failed call do not
  count as rejections.
- **One completion, one with rejections (exit 3).** HTTP transaction 20
  reports one rejected data point. Its sent total is unknown: the receipt
  counts for both checks, but partial versus total rejection is unresolved.
  Three other attempts remain unknown. Check the transport, unlinked
  markers and per-request issues separately.
- **Two zero counts (exit 3).** The early gRPC receipt cannot be linked.
  Successful transport alone establishes neither export completion nor
  acceptance. A missing receipt is not a timeout.

Both [client checks](cli-recipes.md#compare-client-completions) compare
counts, not identities. A difference adds a gap; equality cannot erase
one. Repeated attempts at different positions count independently. Neither
check infers how many unique items were delivered or retried.

## Supply A Trace

An `otlp_exchange_trace` v1 contains **one unchanged source** plus two
independent lists of metadata from an observer of that same exchange.
It is not a raw OTLP payload or a report generated by the capture CLI.
Here is a complete OTLP/HTTP example on HTTP/2:

```json
{
  "schema_version": 1,
  "kind": "otlp_exchange_trace",
  "source": {
    "schema_version": 1,
    "kind": "http2_exchange_trace",
    "connections": [{"events":[
      {"from":"client","frame":{"type":"request_headers","stream_id":1,"end_stream":false}},
      {"from":"client","frame":{"type":"data","stream_id":1,"data_octets":160,"flow_controlled_octets":160,"end_stream":true}},
      {"from":"server","frame":{"type":"response_headers","stream_id":1,"status":200,"end_stream":false}},
      {"from":"server","frame":{"type":"data","stream_id":1,"data_octets":4,"flow_controlled_octets":4,"end_stream":true}}
    ]}]
  },
  "requests": [
    {"at":{"connection_index":0,"stream_id":1,"event_index":0},"signal":"traces","sent_items":"5"}
  ],
  "responses": [
    {"at":{"connection_index":0,"stream_id":1,"event_index":3},"signal":"traces","partial_success":{"rejected_spans":"2"}}
  ]
}
```

This yields 3 accepted and 2 rejected spans. A request marker identifies
an independently verified OTLP POST or Export RPC. A response marker
means an observer decoded an Export response of that signal, **not**
merely a status, a frame boundary or an empty buffer. Omit the response
marker when the body is unknown or the call failed.

| Source inside the envelope | Request `at` | Response `at` |
| --- | --- | --- |
| [HTTP/1.1](http-evidence.md) `http11_request_timing` | `connection_index` + absolute `socket_transaction_index` of a retained POST | Same FIFO transaction, never the position of a 100/103 response. |
| [OTLP/HTTP over HTTP/2](http2-evidence.md) `http2_exchange_trace` | `connection_index`, `stream_id`, `event_index` of client request headers | Same connection and stream, event ending the response. |
| [OTLP/gRPC](grpc-evidence.md) `grpc_exchange_trace` | Same three coordinates on the gRPC request headers | Same connection and stream, DATA event completing the sole response message, not the trailers. |

Indexes are zero-based. HTTP/1.1 `link.transaction_index` is relative to
the retained array; `socket_transaction_index` includes the rolling
offset. HTTP/2 event indexes are connection-local. Marker array order is
irrelevant. A matching position is a consistency check, not proof that
someone annotated the correct file. Do not combine different runs.

- Use `traces` with `rejected_spans`, `metrics` with
  `rejected_data_points`, or `logs` with `rejected_log_records`.
- `sent_items` is optional. Counts are nonnegative signed 64-bit integers
  or canonical unsigned decimal strings in the same range. A rejected
  count cannot exceed a known sent count. A missing value is not JSON null.
- Omit `partial_success` if absent in the decoded response. Inside it, an
  absent counter defaults to zero. Set `message_present: true` for a
  nonempty diagnostic, without copying the text. Only a zero rejection
  count with that flag is `warning_only`. This is a subset of full success.
- Never include resource attributes, span IDs, URLs, headers, credentials,
  log bodies, protobuf bytes, status details or diagnostic text. Keep
  source files private. The transport reader retains its own redaction
  rules, including an optional scope digest.

## Missing Evidence And Limits

The [rolling example](fixtures/otlp-evidence-http-gaps-synthetic.json)
has a retired transaction, a GET, an orphan, a signal mismatch, an
unknown batch size and a pending export. The [gRPC gaps example](fixtures/otlp-evidence-grpc-gaps-synthetic.json)
has a late message after reset, an independent successful stream, a
trailers-only OK, a missing code and multiple response messages. Both
return **3** without discarding valid observations.

Plain [HTTP](http-evidence.md), [HTTP/2](http2-evidence.md) and
[gRPC](grpc-evidence.md) inputs are also accepted. They yield
`scope: transport_only`, the native validated report under `transport`,
and **no** export summary. A saved prefix, sequence or directional HTTP/2
capture cannot be used as the source of an annotated trace.

`--json` returns `otlp_evidence` v1. Item counts are exact decimal strings.
Per-signal `known_*` sums include only available counts; compare each with
its `unknown_*_counts` before interpreting a zero. Per-export null and
text `?` mean unknown. Counts are never summed across units.

| Exit | Meaning |
| --- | --- |
| 0 | `observed`, including known failures and rejections. |
| 3 | `gaps` or `no_observations`. Read stdout. Inspect `gap_connection_indexes`, inherited transport gaps and unlinked marker reasons. |
| 2 | Invalid options, file or inconsistent schema/counts. No partial stdout; JSON stderr carries `evidence_otlp_options_invalid`, `evidence_otlp_read_failed` or `evidence_otlp_report_invalid`. |

An HTTP/1.1 [saved summary mismatch](http-evidence.md#machine-contract)
can cause exit 3 even with no missing connections. See the transport
section in text or `transport.summary_check.differing_fields` in JSON.
It does not convert an acknowledged export into a rejection or create
an unlinked marker.

For [HTTP/2](http2-evidence.md#association) and
[gRPC](grpc-evidence.md#status-and-reset), the text also identifies
inherited gaps. Distinguish an incomplete capture from a pending stream,
missing status or partial message. An observed reset alone does not imply
a lost export. For **transport** completions, use the corresponding
transport reader on the original trace. The OTLP reader compares only
linked export outcomes, not all HTTP or RPC completions.

One regular non-symlink UTF-8 JSON file, at most 16 MiB. The original
source limits still apply (2 MiB for HTTP/2 and gRPC). At most 8,192
request and 8,192 response markers. Duplicate positions within one list,
mixed signal counters and impossible counts are invalid. No live
collector, decoding, retries or runtime writes. The existing
[prepared OTLP entries](book/reference-otlp-surface.md) are separate.

Rust API: `gewyvern::evidence::otlp::diagnose(&str)`.
See the [reader tests](../tests/otlp_evidence_tdd.rs) and
[CLI contract](../tests/machine_error_contract_tdd/otlp_evidence.rs) and
[in-memory measurements](performance-baselines.md#saved-otlp-reader).

## Maintaining the export rules

[export.gewy](../src/evidence/otlp/export.gewy) defines the offline decisions.
Transport success alone leaves the export unknown. Only a linked receipt
with validated item counts can establish success or rejection. Exact counts
stay in Rust; rules distinguish zero from unknown without narrowing them.
The [transport adapter](../src/evidence/otlp/transport.rs) supplies positions,
not a second copy of the HTTP or gRPC pairing algorithm.

Use `cargo dev check evidence otlp` to preflight the rules and
`cargo dev test evidence otlp` for the [Rust bindings](../src/evidence/otlp/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test otlp_evidence_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.
