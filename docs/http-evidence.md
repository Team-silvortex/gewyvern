# Read Saved HTTP/1.1 Evidence

Which request took the longest? Did the client see only an interim
response? Was the last upload still in progress? The native CLI can answer
these questions from **one saved JSON report** from
[`capture-http-status`](live-http-status.md). It does not make requests,
start a collector, open sockets, load runtime configuration or write state.
The reader does not require Linux, BPF privileges or the original client.

## Try It Offline

From the checkout with a current build on your path:

```sh
gewyvern evidence http --report docs/fixtures/http-evidence-timing-synthetic.json
```

The sample has four completed requests. The `100` and `103` seen during the
POST are not additional requests. Total times are 4, 9, 12 and 75 ms.
P50 is **9 ms**; P95 and P99 are **75 ms**. Start at
`connections[0].transactions[1]`: the GET received a 503, and 70 ms of
its 75 ms elapsed between request completion and the first byte of the
final response. A separate 200 ms idle interval is not request time.
This does not establish which component caused the delay.

Now try a report that ends mid-transfer:

```sh
gewyvern evidence http --json --report docs/fixtures/http-evidence-rolling-synthetic.json
```

Expect **exit 3** and a report on stdout. The first retained transaction on
this socket has absolute index 17. Its 9 ms duration is the only sample.
One later request is still pending, while a separate upload is unfinished.
The client saw 24 response bytes with 8 remaining, and uploaded 16 bytes
with 5 left **in this chunk**, not necessarily in the upload. The socket
was quiet for 50 ms when observation stopped. That is not a timeout.

This synthetic fixture deliberately has stale summaries. The reader
reports three discrepancies in `summary_check.differing_fields`, keeps the
observations and recomputes the result. There are 17 retired completions
and 1 retained completion, not 999. Retired transactions do not enter the
percentiles. The separate unanchored-packet counter is a capture gap.

## Compare Client Completions

If the client counted completed requests for the **same traffic and time
window**, pass its count separately. Include completed error responses
such as 503. Do not use requests started, successful responses only, or
the number of connections. Without a comparable client count, omit the
option. These examples use the current checkout:

```sh
gewyvern evidence http --report docs/fixtures/http-evidence-timing-synthetic.json --client-completed 5
gewyvern evidence http --report docs/fixtures/http-evidence-rolling-synthetic.json --client-completed 18 --json
```

Both examples exit **3**, for different reasons:

- The first supplies a deliberately high client count. The report has
  four completions, so the difference is one. The original `incomplete`
  remains false and the same four samples determine the percentiles.
- The second agrees on 18 completions (17 retired + 1 retained). Only
  the retained completion has a duration here. Agreement does not clear
  the pending request, unfinished upload, counter or stale summary.

**A difference is not a loss count.** Suppose the client reports 512
completions and the reader counts 504. Check the connection rows before
interpreting the [latency sample](live-http-status.md#timing-sample-coverage):

| What the report shows | What can be concluded |
| --- | --- |
| One `sequence_discontinuity` row, no pending requests | Pairing was withheld for that connection. How many requests it carried is unknown. If recorded, the direction and relative offset describe the discontinuity, not its cause. |
| Eight pending requests on an `awaiting_final` row | Eight requests are present without complete final responses at observation stop. The count alone cannot match them to the client's results. |

Neither case contributes eight extra latency samples. See the
[paired synthetic regression](../tests/http_tdd/http_capacity.rs).

## Choose the Right Evidence

Pass the JSON on stdout from **one** of the following commands, not a
status file, benchmark receipt, API export or a previous diagnostic.
The reader recognizes schema version 1; no mode flag is needed.

| Capture mode | What the offline reader counts | Limit |
| --- | --- | --- |
| [Default](fixtures/http-evidence-prefix-synthetic.json) | First verified HTTP/1.1 status prefix per connection. The sample has 103, 503 and one non-HTTP/1.1 prefix. | Neither a complete response nor the final status after an interim. |
| [Response sequence](fixtures/http-evidence-sequence-synthetic.json) | Ordered framed statuses, up to 32 per socket. The sample has two interim and four final responses, then a partial body. | No request pairing or latency. A staged close-delimited response needs an observed FIN, not a reset. |
| [Request timing](fixtures/http-evidence-timing-synthetic.json) | FIFO pairs with the observed method and final status. Up to eight frames per direction, including interim responses. | A pending request has null final timings. Early headers, an unfinished upload and repeated segments are not extra completions. |
| [Request timing with rolling](fixtures/http-evidence-rolling-synthetic.json) | Same metrics on retained records. The offset counts retired completions per accepted socket. | No reconstruction of retired durations, per-code histories or lifetime histograms. |

These reports cover the scoped plaintext IPv4 loopback observer. They
do not decrypt HTTPS or describe HTTP/2 or HTTP/3. Do not join a DNS
report to an HTTP report by arrival order, path hash or port.

To check a retained export POST against an independently observed OTLP
response, see [saved OTLP evidence](otlp-evidence.md). A status code is
not an item count.

## Machine Contract

`--json` returns `http_evidence` v1. Read `source_kind` first. The
`observations` array preserves the source connection order, including
withheld rows. All indexes are zero-based. `by_status` counts the codes
visible in this mode: prefixes in the default mode, otherwise interims
and finals. `verified_prefixes`, `interim_responses` and `final_responses`
distinguish those units. Only timing mode emits `timing_summary`.

| Exit | Result |
| --- | --- |
| 0 | `observed`: at least one status observation and no detected gap. A fully observed 4xx or 5xx is still evidence. |
| 3 | `gaps` or `no_observations`: read stdout. A missing final response does not establish cancellation, timeout or packet loss. |
| 2 | Invalid options, unreadable file or inconsistent observations. With `--json`, stderr contains a single machine error and stdout is empty. |

The input error codes are `evidence_http_options_invalid`,
`evidence_http_read_failed` and `evidence_http_report_invalid`.
Use a regular, non-symlink UTF-8 file no larger than 16 MiB. The reader
checks scope, ports, unique canonical cookies, map and frame limits,
outcome-specific observations, FIFO constraints and loss accounting.

- **Client count:** `--client-completed N` accepts an unsigned decimal
  integer from 0 through 18446744073709551615, once, in timing mode only.
  Only this option adds `completion_check`: `client_completed`,
  `observed_completed`, `absolute_difference` and `relation` (`equal`,
  `client_higher` or `observed_higher`). A mismatch gives `gaps`.
  Equal counts prove neither shared scope nor request identity.
- **Coverage:** `incomplete` is the collector's bit. Nonzero TCP counters
  and incomplete outcomes must agree with it. A verified prefix can
  survive an unfinished tail. A conflicting or discontinuous stream
  withholds exchanges. Compare `timing_summary.coverage.by_outcome` with
  `pending_requests`; a withheld row is not eight inferred lost requests.
  `gap_connection_indexes` lists all affected source rows. Text shows up
  to four in source order, reserving space for withheld pairs, sequence
  offsets, pending requests and unfinished uploads in timing reports.
  In timing mode, `withheld_connection_indexes` lists just the
  rows with pairing suppressed (`conflicting`, `sequence_discontinuity`,
  `invalid_map_record` or `missing_direction`). It is omitted when empty.
  Counter-only gaps and stale summaries do not invent rows.
- **Timing:** the [same calculation as the capture CLI](../src/evidence/http/metrics.rs)
  uses nearest rank on complete requests, globally, by method, status and
  class. A zero is a real sample; no samples yields null percentiles.
  Text chooses readable time units. JSON keeps exact nanoseconds.
  `metrics.total_ns.slowest` locates a source connection and retained
  transaction. `socket_transaction_index` includes the rolling offset.
  `phase_attribution` separates observed phase sums from a strict-majority
  inference across the slowest request and the inclusive P95 tail.
- **Cross-check:** when supplied, check completed, pending and unfinished
  counts, total-time sample count and P50/P95/P99, coverage flag and
  connection counts, retired and observed completion counts, and the
  lifetime completion count. The coverage maps `by_outcome` and
  `nonzero_counters` must match by key and count, not just by sum.
  A missing map makes no claim; an explicit null disagrees. Each map
  allows up to 64 unique keys (64 UTF-8 bytes each) with unsigned 64-bit
  counts. Malformed or duplicate entries are input errors. Only fields in
  `summary_check.checked_fields` were compared. A mismatch gives `gaps`
  without changing `incomplete`. Matching values do not authenticate the
  file. No saved aggregate supplies new samples.
- **Privacy:** output omits cgroup paths, local ports, socket cookies, URLs,
  headers and bodies. It retains a SHA-256 of the scope path, remote TCP
  port, status codes, methods, relative progress and times. A path hash
  is not an anonymization guarantee or a host identity. Keep originals
  private.

See [offline regression tests](../tests/http_tdd/evidence.rs) and
[CLI tests](../tests/machine_error_contract_tdd/http_evidence.rs).

## Maintaining the response rules

[response.gewy](../src/evidence/http/response.gewy) defines the offline decisions.
Prefixes and framed responses have separate populations. A valid prefix
can report 101, but the framed decoder does not support protocol upgrades.
The policy assigns coverage gaps and status counters. Body boundaries,
FIFO validation and [timing arithmetic](../src/evidence/http/metrics.rs)
stay in Rust.

Use `cargo dev check evidence http` to preflight the rules and
`cargo dev test evidence http` for the [Rust bindings](../src/evidence/http/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test http_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.
