# Diagnose Saved gRPC Evidence

Available since Gewyvern 2.9.2.

**HTTP 200 is not an RPC verdict.** Compare the HTTP status to the
`grpc-status` actually observed on the same stream. Keep stream resets,
missing trailers and incomplete messages separate.

## Try It

Run from a checkout with this reader built. The examples are synthetic
and need no server, capture privilege, runtime directory or network.

```sh
gewyvern evidence grpc --report docs/fixtures/grpc-evidence-status-synthetic.json
gewyvern evidence grpc --report docs/fixtures/grpc-evidence-streaming-synthetic.json --json
gewyvern evidence grpc --report docs/fixtures/grpc-evidence-unresolved-synthetic.json
```

In the [first example](fixtures/grpc-evidence-status-synthetic.json), all
three requests have HTTP 200. Read `exchange_summary.http_200_rpc_errors`:
it is **2**, not zero. `exchange_summary.http_200_rpc_error_indexes` is
`[0, 1]`, pointing directly into `exchange_summary.requests`.

| Request | Stream | Observed result |
| --- | ---: | --- |
| 0 | 1 | A message followed by `13 INTERNAL` at event 8. The earlier HTTP 103 was informational. |
| 1 | 3 | `14 UNAVAILABLE` at event 5, in the first and only final response header block. It finishes before request 0. |
| 2 | 5 | Explicit `0 OK` at event 13. |

For example, `exchange_summary.requests[0].status_at` is 8 and its
`connection_index` is 0. In `transport.observations[0].events[8]` the
`request_index` is 0. Follow that same index into
`transport.exchange_summary.requests[0]` to inspect the two half-closes,
informational responses and transport state. All indexes are zero-based.
Request indexes are report-wide; event indexes are local to one connection.

For telemetry exports, a zero RPC status is only one layer of evidence.
Use the [OTLP reader](otlp-evidence.md) with the original gRPC trace and
independent export markers to check for rejected items.

## Compare Client Completions

Count calls with an explicit terminal `grpc-status` for the same scope and
time window, **including nonzero codes**. Do not use a count of successful
calls, messages, HTTP 200 responses or all calls that stopped locally.
If client-side errors and cancellations without a received status cannot
be separated, omit the comparison. Try these examples in the current checkout:

```sh
gewyvern evidence grpc --report docs/fixtures/grpc-evidence-resets-synthetic.json --client-completed 2
gewyvern evidence grpc --report docs/fixtures/grpc-evidence-partial-synthetic.json --client-completed 1 --json
gewyvern evidence grpc --report docs/fixtures/grpc-evidence-unresolved-synthetic.json --client-completed 0 --json
```

- **Resets, exit 0:** four requests, three resets, two results. Two streams
  reset without a status. Stream 5 has status 7 before its reset and counts
  once. On another connection, stream 1 returns status 0.
- **Partial, exit 3:** the one status agrees with the client. Incomplete
  messages remain visible. A partial message is not a missing RPC result.
- **Unresolved, exit 3:** zero linked results agrees with zero. Two missing
  statuses, one pending call, one ambiguous call and one reset without
  status stay distinct. A code arriving after reset cannot settle the call.

The option accepts one unsigned decimal `u64` with `grpc_exchange_trace`
only. Transport-only reports with this option return **2**. The optional
top-level `completion_check` follows the [HTTP/2 comparison fields](http2-evidence.md#compare-client-completions)
but `observed_completed` is `status_ok + status_error`, never the number
of closed streams. A difference means `gaps`, not a loss count. It does not
change `transport`, message counts or `gap_connection_indexes`.

An early RPC error can coexist with an unfinished upload. Look for
`pending_ends: "request"` on the corresponding
`transport.exchange_summary.requests[i]`. With a saved capture instead,
`transport.incomplete` may be true solely because of TCP counters. There
may be no specific affected connection and no basis for an RPC count.

## Choose The Input

| Input | Result |
| --- | --- |
| [`grpc_exchange_trace` v1](fixtures/grpc-evidence-streaming-synthetic.json) | An independent observer identified the gRPC requests and supplied ordered frame metadata. The result includes the HTTP/2 projection under `transport` and a separate RPC `exchange_summary`. |
| [Saved HTTP/2 reports](http2-evidence.md) | All four `capture-http2` v1 formats and `http2_exchange_trace` v1 are accepted as `transport_only`. Inspect `transport`, but there is **no** RPC summary. Even HTTP 200 plus END_STREAM supplies no terminal RPC code. |

The [prepared gRPC fixture entries](book/reference-grpc-surface.md) can
identify a status **being present**, not its value. Neither that result
nor a live HTTP/2 report exports the annotated trace. Do not relabel a
capture, interleave its directional lists, or insert assumed statuses.
In transport-only text, reset examples point to the HTTP/2 connection and
sender's event list. Examples prioritize distinct terminal frames and
reset senders; use `--json` for all positions. A server-only capture cannot
establish whether the client sent a reset. Neither case establishes an RPC outcome.

## Supply An Annotated Trace

Start each row at the start of one connection. Use the [ordered HTTP/2
frame schema](http2-evidence.md#supply-an-ordered-trace), including its
direction, stream-ID, DATA and window rules. The extra fields below are
on the **event**, next to `frame`. This example reports an immediate
permission error, not a successful RPC:

```json
{
  "kind": "grpc_exchange_trace",
  "schema_version": 1,
  "connections": [{
    "events": [
      {"from":"client","frame":{"type":"request_headers","stream_id":1,"end_stream":false},"grpc_request":true},
      {"from":"client","frame":{"type":"data","stream_id":1,"data_octets":5,"flow_controlled_octets":5,"end_stream":true},"message_headers":[{"compressed":false,"message_octets":0}]},
      {"from":"server","frame":{"type":"response_headers","stream_id":1,"status":200,"end_stream":true},"grpc_status":7}
    ]
  }]
}
```

- **Request:** `grpc_request: true` is required on every client
  `request_headers`. It means the observer independently identified
  this RPC. Use only gRPC requests in the annotated stream set.
- **Response:** supply the HTTP `status` on server `response_headers`.
  Put the optional integer `grpc_status` (0 through 16) on server
  `trailers` or a final `response_headers` with `end_stream: true`
  (Trailers-Only). Omit an unknown code. Do not send null, an HTTP
  fallback, a status message or client trailers.
- **DATA:** `message_headers` is required on every DATA in either direction.
  It lists, in order, the gRPC prefixes whose **fifth byte** arrives
  in that frame. Each entry contains only `compressed` (boolean) and
  `message_octets` (unsigned 32-bit wire length after the prefix). Use
  `[]` for no completed prefix, including an empty DATA frame. Do not
  include padding or the five-byte prefix in `message_octets`.
- **Other frames:** supply only `from` and `frame`. Keep resets, GOAWAY,
  SETTINGS and grants in order. Never export paths, service or method names,
  credentials, raw headers, `grpc-message`, status details or message bytes.

### Messages

In the [streaming example](fixtures/grpc-evidence-streaming-synthetic.json),
stream 1 starts a client prefix at event 1 with three bytes. Event 6
finishes that prefix, carries its three-byte body and a complete empty
message. The two header markers are **both** on event 6. Its two extra
flow-controlled octets are padding, not message data. Event 11 is an
empty DATA with END_STREAM and contributes no message.

The reader follows the [gRPC record and response
framing](https://github.com/grpc/grpc/blob/master/doc/PROTOCOL-HTTP2.md)
independently per connection, stream and sender. Each complete message
has `started_at`, `header_at`, `completed_at`, the compressed flag and
the encoded length. It does not decode, decompress or verify contents.

`exchange_summary.client` and `server` aggregate **complete** messages.
`repeated_client` and `repeated_server` count requests with more than one
complete message on that side; `repeated_both` is their intersection.
These are observed shapes, not service definitions. An [unfinished prefix
or body](fixtures/grpc-evidence-partial-synthetic.json) stays in `partial`
on that request and creates a gap without erasing a known terminal code.
Text samples distinct interruption stages and unlinked marker reasons
before repeating examples. Read JSON for every request and marker.

### Status And Reset

- `status_ok` and `status_error` count explicit [gRPC
  codes](https://grpc.io/docs/guides/status-codes/) on associated requests.
  `http_200_rpc_errors` is the subset of nonzero results with final HTTP
  status 200. Even for another HTTP status, the reader preserves the actual
  RPC code and does not apply a [client fallback mapping](https://grpc.github.io/grpc/core/md_doc_http-grpc-status-mapping.html).
- A [reset](fixtures/grpc-evidence-resets-synthetic.json) records the sender,
  event and HTTP/2 error code. On an unambiguous stream a reset **before**
  the response end and without a `grpc-status` is `reset_without_status`. If the
  response already ended, a later reset preserves the linked terminal
  status or, if none was seen, the `missing_status` gap. The reset itself
  never adds a completion.
- [Missing or conflicting evidence](fixtures/grpc-evidence-unresolved-synthetic.json)
  remains visible. A response end without a code is `missing_status`.
  GOAWAY alone does not finish a pending request. A duplicate start on
  an active ID makes that association ambiguous. Unlinked codes and message
  prefixes are listed separately in `exchange_summary.unlinked`, never
  counted as new RPC results. Each records the original position, sender,
  stream ID and transport `issue`.
  Reusing a stream ID on a new connection is independent.

## Output And Limits

`--json` returns `grpc_evidence` v1. Text shows bounded examples, prioritizing
nonzero codes on HTTP 200. A valid known RPC error is evidence, not a CLI
execution failure. A known status can coexist with a partial message, an
unfinished upload or another transport gap.

| Exit | Meaning |
| --- | --- |
| 0 | `observed`: usable RPC evidence, including explicit errors or observed resets. |
| 3 | `gaps` or `no_observations`: inspect stdout, `scope`, `gap_connection_indexes` and `transport`. Transport-only input never exits 0. |
| 2 | Invalid arguments, read failure or inconsistent input. With `--json`, stderr carries `evidence_grpc_options_invalid`, `evidence_grpc_read_failed` or `evidence_grpc_report_invalid`. No partial output. |

Read one regular, non-symlink UTF-8 JSON file up to 2 MiB. Annotated traces
allow up to 64 connections, each with 1..256 events and at most 32 completed
prefixes per DATA. Missing a required marker or supplying impossible marker
counts on a linked stream is invalid input. A prefix or body still incomplete
at the end is a gap, not a reason to allocate its declared length. Ordinary
HTTP/2 inputs retain [their own limits](http2-evidence.md#output-and-limits).

## Reproduce The Checks

Rust callers can use `gewyvern::evidence::grpc::diagnose(&str)` or
`diagnose_with_client_completed(&str, u64)` in the same module.

```sh
cargo test --locked -p gewyvern --test grpc_evidence_tdd --test http2_evidence_tdd
cargo test --locked -p gewyvern --test machine_error_contract_tdd -- grpc_evidence
```

The [negative control](../tests/grpc_evidence_tdd.rs) uses only selected
fields from an [earlier Linux HTTP/2 trailer run](fixtures/gewyvern_http2_trailers_linux_x86_64_20261207.json).
It is not evidence of a new live gRPC capture. The [framing
tests](../tests/grpc_evidence_tdd/framing.rs) exercise split and coalesced
messages without using message contents. See the [in-memory
benchmark](performance-baselines.md#saved-grpc-reader) for the larger inputs.

## Maintaining the status rules

[status.gewy](../src/evidence/grpc/status.gewy) defines the offline decisions.
An ambiguous stream takes precedence over a status annotation. A known
gRPC status takes precedence over a later reset. HTTP 200 can highlight an
RPC error but cannot supply an RPC status. The [product adapter](../src/evidence/grpc/exchange.rs)
checks transport indexes; the host tracks messages without linking HTTP/2.

Use `cargo dev check evidence grpc` to preflight the rules and
`cargo dev test evidence grpc` for the [Rust bindings](../src/evidence/grpc/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test grpc_evidence_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.
