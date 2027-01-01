# Diagnose Saved HTTP/2 Evidence

Available since Gewyvern 2.9.2.

**Did another stream finish while mine was reset?** Start with the saved
capture. **Which request got which status, and how much credit remained?**
That needs an independent recording with request markers and a known order
across both senders. The reader does not turn two capture lists into a
timeline.

## Try It

From the checkout root, use a build containing the reader. No Linux
privileges, service, network, capture setup or runtime state are needed.

```sh
gewyvern evidence http2 --report docs/fixtures/http2-evidence-flow-synthetic.json
gewyvern evidence http2 --report docs/fixtures/http2-evidence-ordered-synthetic.json --json
gewyvern evidence http2 --report docs/fixtures/http2-evidence-unresolved-synthetic.json
```

The first example shows 44 server body octets, 2 padding octets and 46
flow-controlled octets. The second links three requests, two with both
ends observed and one reset. The third deliberately exits **3** with a
usable report: a response after a reset, an unfinished request and an
unmatched response on another connection.

## Compare Client Completions

Use the current checkout and an independent client count for the **same
requests and observation window**. Count exchanges where both the request
and response ended, including HTTP errors. Do not count requests started,
reset frames, individual END_STREAM flags or successful responses alone.
If the client counts cancellations as completions, omit this option.

```sh
gewyvern evidence http2 --report docs/fixtures/http2-evidence-ordered-synthetic.json --client-completed 2
gewyvern evidence http2 --report docs/fixtures/http2-evidence-ordered-synthetic.json --client-completed 3 --json
gewyvern evidence http2 --report docs/fixtures/http2-evidence-unresolved-synthetic.json --client-completed 1 --json
```

| Example | Observations | Exit |
| --- | --- | --- |
| Ordered, client 2 | Two complete exchanges. Stream 5 reset; it is neither pending nor a third completion. | **0** |
| Same file, client 3 | `client_higher` by one. No connection row changed. The count cannot identify the unmatched request or prove loss. | **3** |
| Unresolved, client 1 | Counts agree. Stream 5 on connection 0 is still missing its response end. Two association issues also remain. | **3** |

`--client-completed N` accepts one unsigned decimal `u64` only with
`http2_exchange_trace`. Directional captures cannot establish this count
and return **2**, not zero completions. Only the option adds a top-level
`completion_check`: `client_completed`, `observed_completed` (recomputed
`exchange_summary.complete`), `absolute_difference` and `relation`
(`equal`, `client_higher` or `observed_higher`). A mismatch sets `gaps`
without inventing a connection index. Equality neither verifies individual
requests nor clears existing gaps or an empty observation.

When only the response end is missing, the text preview distinguishes
requests with no final response headers from responses that have started.
Both have `pending_ends: "response"` in JSON; check `status` to tell them
apart. Neither proves a timeout.

## Read A Capture

Pass the unmodified JSON from [`capture-http2`](live-http2.md). All four
v1 sources preserve order **within** a sender, not across senders.
The examples are synthetic, not new live qualification.

| Input kind | What to check |
| --- | --- |
| [`http2_server_frames`](fixtures/http2-evidence-server-synthetic.json) | Server END_STREAM on stream 3, reset on stream 1 and connection GOAWAY. No client lane. |
| [`http2_stream_directions`](fixtures/http2-evidence-resets-synthetic.json) | `--client-resets`. Stream 1 is reset by opposite senders on different sockets. Code 8 means CANCEL. Never join on the number alone. |
| [`http2_push_settings`](fixtures/http2-evidence-push-synthetic.json) | `--push-settings`. Check each promise against the round acknowledged at that promise, not the final setting. Reserving a pushed stream is not a response. |
| [`http2_stream_flow`](fixtures/http2-evidence-flow-synthetic.json) | `--stream-flow`. Detailed DATA, WINDOW_UPDATE and INITIAL_WINDOW_SIZE. Check both directions' accounting against the events. |

- `observations[i]` refers to `connections[i]`. Inspect `server.events` and,
  when captured, `client.events`. In `streams`, sorted by ID on each
  socket, `end_stream_indexes` and `resets[].event_index` refer to the
  sender's original list. One END_STREAM closes only that sender's half.
  A GOAWAY last stream ID is not a per-request verdict.
- `totals.streams` counts distinct (connection, stream) pairs with stream
  metadata, not requests. `multi_stream_connections` counts sockets with
  more than one such ID. `interleaved_data_connections` requires a return
  to a previous ID in **one sender's** DATA subsequence (A, B, A). Neither
  count measures simultaneous open requests.
- A WINDOW_UPDATE from the client grants the **server** credit. Stream 0
  is a connection grant, never a request. Per-stream `data` and
  `granted_to_peer` appear only when individual events establish them.
  Other modes retain directional totals without assigning them to IDs.
  Decimal strings preserve exact octet totals.
- [An incomplete direction](fixtures/http2-evidence-gaps-synthetic.json)
  contributes no guessed prefix. Inspect its outcome, any first
  `sequence_context`, the unaffected peer, `counters` and
  `gap_connection_indexes`. A counter can indicate a gap with no specific
  connection index. A missing or empty list does not prove inactivity.
- Both directions can be `framed` but the PUSH settings association can
  still report `unmatched_ack` or `invalid_map_record`. That is a capture
  gap, not evidence that a specific request is still open.

No capture mode exports request starts, decoded headers, HTTP status,
wall-clock delays, remaining credit or `exchange_summary`. Do not derive
a stall, its cause, successful delivery or a gRPC result from these facts.
For a separately annotated trace with message boundaries and terminal
codes, use the [gRPC reader](grpc-evidence.md).
To compare export acknowledgements with these transport observations, use
the [OTLP reader](otlp-evidence.md) with independent export markers.

## Supply An Ordered Trace

Only use `http2_exchange_trace` v1 when an independent observer knows
the event order from the start of each socket. Do not merge or alternate
the two capture arrays. Include one row per connection, not per request.

```json
{
  "schema_version": 1,
  "kind": "http2_exchange_trace",
  "connections": [{
    "events": [
      {"from":"client","frame":{"type":"request_headers","stream_id":1,"end_stream":true}},
      {"from":"client","frame":{"type":"request_headers","stream_id":3,"end_stream":true}},
      {"from":"server","frame":{"type":"response_headers","stream_id":3,"status":204,"end_stream":true}},
      {"from":"server","frame":{"type":"rst_stream","stream_id":1,"error_code":8}}
    ]
  }]
}
```

`exchange_summary.requests[0]` is reset at event 3. Request 1 completes
at event 2, even though it started second. `peak_open_requests` is 2 on
this socket. `multiplexed_connections` counts sockets whose peak exceeds
one, not a sum of overlapping requests on unrelated connections.

Each `from` is `client` or `server`. Use only the listed fields in `frame`
in addition to its string `type`. Header markers denote complete blocks,
not literal header fields. Do not include addresses, paths, header values,
payloads, credentials or socket cookies.

| `type` | Fields and interpretation |
| --- | --- |
| `request_headers` | Client `stream_id`, `end_stream` (boolean). Only increasing [odd client IDs](https://www.rfc-editor.org/rfc/rfc9113.html#section-5.1.1) in 1..2147483647. No push in this trace format. |
| `response_headers` | Server `stream_id`, `status` (100 or 102..599), `end_stream`. Informational blocks cannot end the stream or replace final headers. |
| `data` | `stream_id`, `data_octets`, `flow_controlled_octets`, `end_stream`. Body plus 0..256 octets of padding overhead, total at most 16384. Empty DATA still counts. |
| `trailers` | `stream_id`. Ends the sender's half. |
| `rst_stream` | `stream_id`, `error_code` (unsigned 32-bit). Ends this exchange, not its siblings. |
| `goaway` | `last_stream_id` (0..2147483647), `error_code`. Connection metadata only. |
| `window_update` | `stream_id` (0 for the connection), `increment_octets` (1..2147483647). |
| `settings_initial_window_size` | `initial_window_octets` (0..2147483647), `delta_octets` (signed difference from this peer's previous advertisement, initially 65535). |

### Association

`observations[i].events[j].request_index` points into the report-wide
`exchange_summary.requests`. Each request carries its connection index
and local event positions for headers, optional informational responses,
ends and reset. Unlinked events keep the observed facts but have no
request index. Look for `issue` on unmatched, reused, out-of-order,
wrong-stage or late events. A duplicate start cannot steal an earlier
response. IDs start afresh on the next socket.

`complete` requires both halves to end, regardless of HTTP success.
`reset` is distinct from `response_ended_then_reset`: preserve a response
that already ended, including a [server NO_ERROR reset after an early
response](https://www.rfc-editor.org/rfc/rfc9113.html#section-8.1).
A later reset does not undo two already observed ends. `pending` and
`ambiguous` remain unresolved. GOAWAY alone never settles a request.

Only a `pending` request carries `pending_ends`. This names the **missing**
end: `request` (response ended first), `response` (request ended first)
or `both`. An open request at trace end is not proof of a timeout or a
capture failure. The collector's `incomplete` flag and TCP counters belong
to capture reports, not ordered traces. For explicit RPC results use the
[gRPC completion count](grpc-evidence.md#compare-client-completions).

### Credit Model

`modeled_credit_after` is a calculation, **not a measured sender window**.
It assumes advertisements take effect at their supplied event index and
uses [HTTP/2 flow-control accounting](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.9).
Each sender starts with 65535 octets of connection and initial stream
credit. DATA consumes both, including padding. An empty unpadded DATA
can end a stream at zero cost. The model does not recreate a missing
stream budget from an orphan DATA or a late grant.

- [Stream shrink](fixtures/http2-evidence-ordered-synthetic.json): in
  event 6 the client changes 32 to 10. `adjusted_streams` shows server
  stream 1 at -14 and stream 3 at 10. The connection stays at 65511.
  Events 9, 10 and 12 bring stream 1 to -1, 0 and 1. Negative credit after
  a shrink is not itself a conflict. Only open sending halves participate;
  the lowest stream ID breaks ties. New streams start at the new setting.
- [Connection exhaustion](fixtures/http2-evidence-connection-synthetic.json):
  event 8 grants stream 1 another 19 octets but `connection_octets` is
  still 0. Event 9 grants the connection 13. A stream update cannot
  substitute for a connection update.
- A positive DATA cost above available credit or a balance above the
  31-bit maximum on a grant or resize sets `conflict`. Inspect the input
  order and completeness; this is not a verdict about a live peer.

## Output And Limits

`--json` emits `http2_evidence` v1. Text shows bounded examples with
problems first. All indexes are zero-based. Capture output keeps the
remote port and a scope digest, not the raw cgroup, cookies or local
ports. Top-level capture annotations never override the original rows.

- Read one UTF-8 regular file up to 2 MiB. Capture limits are 64 sockets
  per direction (up to 128 one-sided rows), 24 events per direction
  and 16 client settings rounds. Traces allow up to 64 connections,
  each with 1..256 ordered events.
- **0**: `observed`, including a known reset or 5xx. **3**: `gaps` or
  `no_observations`, with a report on stdout. **2**: invalid options,
  read failure or invalid input. With `--json`, stderr carries
  `evidence_http2_options_invalid`, `evidence_http2_read_failed` or
  `evidence_http2_report_invalid`. No partial report is emitted.

For Rust callers use `gewyvern::evidence::http2::diagnose(&str)` or
`diagnose_with_client_completed(&str, u64)` in the same module.
This is separate from the [runtime machine contract](machine-contract.md).

## Reproduce The Checks

```sh
cargo test --locked -p gewyvern --test http2_evidence_tdd
cargo test --locked -p gewyvern --test machine_error_contract_tdd -- http2_evidence
# Linux only: pass synthetic map rows through the actual report renderers.
cargo test --locked -p gewyvern --lib -- live_capture::linux::http2::offline
```

The [archive checks](../tests/http2_evidence_tdd/field.rs) compare selected
measurements from earlier Linux runs. The archives are not CLI inputs and
do not supply the order of events across directions. The [renderer
checks](../src/live_capture/linux/http2/offline.rs) need no kernel attach.
See the [in-memory benchmark](performance-baselines.md#saved-http2-reader)
for the full-window cases.

## Maintaining the stream rules

[stream.gewy](../src/evidence/http2/stream.gewy) defines the offline decisions.
Only an ordered trace can close a tracked request. Both halves must end;
a reset after the response cannot manufacture a request end. A reused
pending ID becomes ambiguous. The host owns stream identity, ordering and
[credit accounting](../src/evidence/http2/credit.rs).

Use `cargo dev check evidence http2` to preflight the rules and
`cargo dev test evidence http2` for the [Rust bindings](../src/evidence/http2/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test http2_evidence_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.
