# Observe HTTP/1.1 Response Statuses

Use this on Linux to check what status prefix a **new connection from your own
client workload** actually received, including when the prefix spans TCP
segments. Start the observer before making the request. Specify the client's
existing non-root cgroup v2 directory and the HTTP server's TCP port:

```sh
sudo gewyvern capture-http-status \
  --capture-cgroup /sys/fs/cgroup/my-client.service \
  --capture-tcp-port 8080 --capture-seconds 15 --json
```

Use the actual canonical cgroup path, not the server's cgroup. Wait for
`capture-http-status: ready` on stderr. The final JSON goes to stdout at the
deadline (1..300 seconds), or on SIGINT/SIGTERM. Root/BPF privileges, clang,
Linux/BPF headers and libbpf.so.1 are required. The ingress link and maps are
process-owned, not pinned. An empty connection list does not mean HTTP succeeded.

**Default: first prefix.** Rows identify the client socket by its cookie (decimal
string) and local port. `verified_prefix` means the first 13 stream bytes
match `HTTP/1.1 NNN ` for a code from 100 to 599; it is not verification of a
complete HTTP exchange. `not_http11` has no status. Missing or conflicting
prefix evidence also returns no status. Exit 3 means the report is incomplete:
check the per-connection outcomes and the counters for unanchored payload,
missing socket cookies, invalid observations or exhausted capacity. Exit 0
is not a claim that every HTTP request was successful.

**Scope.** Client ingress only unless you opt into [request timing](#request-timing).
All modes require IPv4 loopback interface (ifindex 1) and both
addresses in 127/8, explicit server port, direct unfragmented TCP. A captured
SYN-ACK anchors the offsets. In default mode, kernel maps retain only matching literal/digit
masks, not raw bytes, URLs, headers, or bodies. They hold at most 64 socket
identities for the entire run, without eviction or attaching to old connections.
By default only the first prefix is classified, not every response on keep-alive, the final
response after a 1xx, or a request/response transaction. No TLS, IPv6, general
TCP reassembly, DSL export/replay, installed service or rolling API windows.

**Linux evidence.** The [field record](fixtures/gewyvern_http_status_cli_linux_x86_64_20261127.json)
distinguishes controlled segmentation/decoy traffic from a real unprivileged
Caddy server. To reproduce, build `production_capture_linux_tdd` with all
features and run the ignored `http_status::production_cli_http_status` and
`http_status::caddy::production_cli_caddy` cases as root, setting
`GEWY_HTTP_STATUS_OUT` and `GEWY_HTTP_CADDY_OUT` to separate fresh absolute
directories. The second case uses the installed Caddy and setpriv binaries,
not an external site or the validation BPF producer.

## Response Sequence

For a known plaintext GET/POST client that reuses connections, add
`--response-sequence` to the command above. Check `capture-http-status --help`
first: this is a workspace feature, **not** in the CI #108 package binaries.
It uses the same ingress scope and requires the same SYN-ACK. Report kind
`http11_response_sequence` replaces the single `status` and `prefix_segments`
with an ordered `statuses` array and `server_payload_segments` per socket.
It does not observe requests or pair them with responses. In particular,
`[103,503]` contains an interim status and a final status, not two requests.

| Observed bytes | Sequence result |
| --- | --- |
| Three complete keep-alive responses | `framed`, e.g. `[200,503,404]`. This says nothing about future responses on an open socket. |
| Only a complete interim 103 | `awaiting_final`, `[103]`. |
| A complete 204 then a truncated 500 body | `partial_response`, `[204]`. An empty socket or a partial first message yields `[]`. |
| Two data chunks, zero chunk, trailer section and its final empty line, then a complete 404 | `framed`, e.g. `[203,404]`. No extra event for a chunk or trailer. |
| Zero chunk but missing the last LF of the trailer section | `partial_response`. No status for this response. |
| Body without length or transfer coding, followed by an in-order server FIN | `close_delimited`. Includes the last status. |
| Same body, but server reset or no server FIN before capture stops | `reset_before_eof` or `awaiting_eof`. Keeps only earlier complete statuses. |
| Other or stacked transfer codings, length plus transfer coding, or protocol switch (101) | `unsupported_framing`. No attempt to find a new status line after losing the boundary. |
| Duplicate length or transfer field, invalid size or separator, or length/transfer field in trailers | `malformed_frame`. |
| A TCP gap, overlap or concurrent update | `sequence_discontinuity` or `conflicting`; no statuses are trusted for that socket. |

The parser requires CRLF and records a status only after the complete frame.
It skips a decimal Content-Length or, since 2.8.3, a single
case-insensitive `Transfer-Encoding: chunked`. It reads hexadecimal sizes,
checks token and quoted extensions, skips exactly the declared data bytes
and waits for the zero chunk **and** the end of the trailers. Informational
responses and 204 have no body or framing fields. A 304 has no body even
with a length or chunked field. Do not use this mode
for HEAD or CONNECT: ingress alone cannot determine their framing. The map
holds numeric parser state and codes, not request data, reason phrases, field
text or body bytes. It never scans a body for HTTP-looking lines.

Limits: 64 sockets per run, 32 statuses per socket including interim responses,
8 KiB of metadata per response (status line, headers, chunk lines, delimiters
and trailers combined), and 16 MiB of body data per response (declared
length, sum of chunk sizes or observed bytes up to the server FIN).
The shared 512-step budget per segment can be reached earlier (one step per
metadata byte, one per contiguous body span). A limit or budget stop reports
`limit_reached` or `segment_budget_exhausted`. Any outcome other than
`framed` or `close_delimited`, or any nonzero capture-error counter, makes
the report incomplete (exit 3). Check
the outcome before using a list: it may contain only the verified prefix.

**Linux evidence.** Two [workspace runs](fixtures/gewyvern_http_sequence_linux_x86_64_20261212.json)
matched each other and reproduced the default cases below. In sequence mode
Caddy returned `[200,503,404]` and `[503,200]` on reused connections. The
observer kept 32 statuses on a 33-response socket, reported the limit and
still observed another connection normally. A controlled peer split a
response across five confirmed cuts, including inside the length digits,
and embedded a complete HTTP-looking 599 in its body: only 200 and 204
were reported.

### Chunked Responses

The [subsequent workspace runs](fixtures/gewyvern_http_chunked_linux_x86_64_20261212.json)
used Caddy 2.6.2 inside a loopback-only network namespace. The client checked
the transfer coding, decoded each chunk and verified the body before reusing
the socket. On the reverse proxy route the upstream withheld the second
chunk until the client read the first. The client verified two data chunks,
a trailer and a later 404 on that connection; the CLI reported `[203,404]`.
The counts and trailer check are **test evidence**, not new CLI fields.

A separate peer sent 278 bytes one at a time, including chunk extensions,
a fake 599 response and a zero-chunk lookalike inside the data. The result
was `[103,200,404]`. Truncation, reset, invalid framing and cumulative length
limits were tested separately. Only the previous empty-chunked control
changed from `unsupported_framing` to `framed`; the evidence records this
change and the added cases relative to the earlier sequence report.

To repeat the comparison, use the same Linux prerequisites
as below with a workspace test binary; no package payloads are needed:

```sh
base=$(mktemp -d /tmp/gw-hseq.XXXXXXXX)
sudo GEWY_HTTP_SEQUENCE_OUT="$base/run" "${TEST_EXE:?set TEST_EXE}" \
  --ignored --exact http_status::packages::sequence::production_http_sequence --nocapture
```

### Close-Delimited Responses

Since 2.8.3, both sequence and timing modes can confirm
the **last** response by an in-order server FIN. This applies only after
complete headers, when a body is permitted and neither Content-Length nor
Transfer-Encoding is present. A `Connection: close` header is neither
required nor sufficient. An orderly close establishes a boundary, not
proof that the application sent everything it intended. A FIN cannot
complete truncated headers, a short fixed-length body or missing chunks.

The [Linux comparison](fixtures/gewyvern_http_eof_linux_x86_64_20261212.json)
checked 24 connections across the two modes and reran 82 existing controls.
Caddy returned 200 then 502 on one connection. The second response had no
length or transfer coding; HTTP-looking 599 lines in the body were ignored.
A controlled peer sent the same 122 bytes to three clients:

| How the connection ended | Published statuses | Outcome | Exit |
| --- | --- | --- | --- |
| Server FIN | `[204,503]` | `close_delimited` | 0 |
| Server reset after the client read the bytes | `[204]` | `reset_before_eof` | 3 |
| Client closed its write side; server still open at capture end | `[204]` | `awaiting_eof` | 3 |

In timing mode the last two cases keep the second status and time null.
A server FIN completes at most one pending response; later pipelined
requests remain `awaiting_final`. Both modes accepted exactly 16 MiB and
reported `limit_reached` for one more byte, even after the server FIN.
To repeat just the 24 new cases, use the same isolated prerequisites below:

```sh
base=$(mktemp -d /tmp/gw-heof.XXXXXXXX)
sudo GEWY_HTTP_EOF_OUT="$base/run" "${TEST_EXE:?set TEST_EXE}" \
  --ignored --exact http_status::packages::eof::production_http_eof --nocapture
```

## Request Timing

To answer **which request got this status?**, use CLI version 2.8.3 or later
and select `--request-timing` **instead of** `--response-sequence`.
This is the only HTTP/1.1 mode that also observes client egress:

```sh
sudo gewyvern capture-http-status --request-timing \
  --capture-cgroup /sys/fs/cgroup/my-client.service \
  --capture-tcp-port 8080 --capture-seconds 15 --json
```

Wait for the ready line before connecting. Each socket in
`http11_request_timing` has a `transactions` array in request order. A row
can look like this (illustrative timing):

```json
{"method":"POST","interim_statuses":[100,103],"status":201,"reuse_idle_ns":null,"request_headers_ns":6120,"request_body_ns":5000000,"final_ttfb_ns":62000000,"response_headers_ns":8700,"response_body_ns":0}
```

- Use uppercase GET, HEAD, POST, PUT, PATCH, DELETE or OPTIONS with a
  path beginning with `/`. Only OPTIONS also accepts the exact target `*`.
  Other methods, partial method names followed by a space, or invalid
  asterisk targets stop parsing with `unsupported_framing`.
  No path, query, header, trailer or body text is exported. Request and
  response bodies can be fixed-length or chunked. Without either framing
  field, a request has no body, but a body-bearing response is
  [close-delimited](#close-delimited-responses).
  A HEAD response ends at the blank line even if
  it advertises a representation length or chunked coding.
- Each interim response must acknowledge the request headers and does not
  advance the queue. The first byte of a final response must already
  acknowledge the complete request. A legitimate early rejection during
  upload can therefore be `unmatched_response`; do not infer success or loss.
- `final_ttfb_ns` measures from observing the last request byte to observing
  the first byte of the **final** response. The observer publishes the time
  only after the response frame completes. This interval includes pipeline
  waiting and observer scheduling, not just server processing. Coalesced
  bytes are timed as the parser reaches them, not by a hardware clock.
- A fully sent request awaiting its response has null `status` and
  `final_ttfb_ns`. An [unfinished upload](#interrupted-uploads) is not a
  transaction yet. Check the connection
  outcome: `awaiting_final`, `awaiting_eof`, `reset_before_eof`,
  `partial_request`, `partial_response` and
  `unmatched_response` all make the run incomplete (exit 3). Earlier verified
  transactions can remain visible. Missing directions, sequence gaps and
  conflicting observations suppress pairing for the affected socket.

The timing mode holds **8 frames per direction per socket**, including
interim responses, with **2,048 steps per segment**. By default it retains
the first frames. Use the [rolling window](#rolling-window) for recent
exchanges. The same metadata and body limits as sequence mode apply.
There is no CONNECT, protocol switch, HTTPS or request matching by URL.

Since 2.8.4, both timing modes fetch up to 32 bytes at a time
into a buffer private to the current TCP segment. This does not change
the budget: one step per metadata byte and one per contiguous body span.
No buffer contents enter the socket maps or the CLI report. The
[Linux boundary checks](fixtures/gewyvern_http_read_window_linux_x86_64_20261212.json)
cover a split CRLF, invalid bytes immediately before and after a read
boundary, a second request after short and long bodies, and a header
that fits in exactly 2,048 steps versus one that needs 2,049.

Within a read, the timing parser can validate several bytes per callback
in the HTTP/1.1 version, request target, ordinary field names and text.
It stops before a delimiter, invalid byte or budget boundary. A field
name stays on the single-byte path while it could still match
`Content-Length` or `Transfer-Encoding`. The [span tests](fixtures/gewyvern_http_spans_linux_x86_64_20261212.json)
split the version across writes in both directions and separately check
the 8 KiB frame metadata limit across six writes. A byte beyond that
limit is not interpreted, even if it would otherwise be malformed.

**Linux evidence.** The [timing comparison](fixtures/gewyvern_http_timing_linux_x86_64_20261212.json)
sent five requests to Caddy in one write. The client and CLI agreed on
GET 200, HEAD 404, POST 503, HEAD 200, GET 404. A separate peer held the
final response for 60 ms after 100 and 103, then sent only its first byte
until the client acknowledged receipt. The measured interval was bounded
by that hold and the client's first-byte observation. A counterexample
sent the first byte of a 413 before upload completion and the rest after:
no final status or response timing was assigned. The test also checks stream limits,
truncation, an extra final response and recovery on a fresh socket.

### Per-Socket Frame Limit

Since 2.8.4, a timing row can include:

```json
{"outcome":"limit_reached","frame_limit":{"per_direction":8,"request":true,"response":true}}
```

The eighth frame alone does **not** trigger a limit. Each true flag means
more payload arrived on that side after all eight slots were used. The
observer stops before parsing the next frame. It cannot say how many more
requests were sent, whether they were complete, or what their statuses were.
Do not treat `limit_reached` as a malformed response. A size limit reached
before the frame cap does not set `frame_limit`.

[Two Linux runs with Caddy](fixtures/gewyvern_http_frame_limit_linux_x86_64_20261212.json)
compared serial POSTs on one connection. The table excludes the fresh
connection used as a control in each capture.

| Replies read by the client | Timed on this socket | Last timed status | Outcome | CLI exit |
| ---: | ---: | --- | --- | ---: |
| 8 | 8 | 503 at index 7 | `framed` | 0 |
| 9 | 8 | 503 at index 7 | `limit_reached` | 3 |
| 10 | 8 | 503 at index 7 | `limit_reached` | 3 |

The client's ninth 408 and tenth 413 did not enter the timing groups.
The new connection in the same capture supplied a 504 at index 0, bringing
each summary to nine samples. No pending requests or capture counter errors
were needed for exit 3. Unlike the [socket admission limit](#timing-sample-coverage),
the affected socket still had a row and contributed verified samples.

A separate peer sent eight 103 responses followed by a 204 for one request.
Only `response` was true: the request remained pending with eight interim
statuses and no final status or latency. The timing comparison below runs
both the Caddy and controlled-peer cases.

### Rolling Window

With 2.8.4 or later, add `--rolling` to `--request-timing`
when you want to diagnose the **end** of a long-lived connection:

```sh
sudo gewyvern capture-http-status --request-timing --rolling \
  --capture-cgroup /sys/fs/cgroup/my-client.service \
  --capture-tcp-port 8080 --capture-seconds 15 --json
```

Each direction still has eight frame slots per socket. When another
slot is needed, the observer retires the oldest completed request, its
interim responses and its final response together. It never evicts an
unanswered request to make room. Nine requests sent before any reply,
or eight interim responses to a single request followed by the final,
can still result in `limit_reached` (exit 3). Normal retirement alone
does not make a capture incomplete. The 64-socket limit is unchanged.

- `timing_summary.completed_requests`, percentiles, groups and slowest
  locators cover **retained samples only**. They cannot describe the
  slowest request or the latency distribution of the entire connection.
  For the whole capture use [lifetime_summary](#lifetime-summary).
- `timing_summary.rolling_window.observed_completed_requests` adds
  `retired_completed_requests` to retained completions. It is not an
  estimate of missing requests. A conflicting or discontinuous socket
  contributes neither samples nor a retired count.
- `transaction_index` still indexes the returned array. Add the row's
  `first_transaction_index` for the zero-based position on the socket.
  The first retained request can have a non-null `reuse_idle_ns` because
  the observer remembers the preceding final response's end time.

In [two Linux runs](fixtures/gewyvern_http_rolling_linux_x86_64_20261212.json),
Caddy served 8, 9, 10, 257 and 1 serial requests on five sockets. All 285
completed: 252 pairs retired and 33 remained timed. The 257-request socket
retained indices 249 through 256. A controlled peer also checked a pipelined
HEAD after 103, a partial upload with 100 and a FIN-delimited response.
To repeat with the isolated test harness below:

```sh
base=$(mktemp -d /tmp/gw-hroll.XXXXXXXX)
sudo GEWY_HTTP_ROLLING_OUT="$base/run" "${TEST_EXE:?set TEST_EXE}" \
  --ignored --exact http_status::packages::rolling::production_http_rolling --nocapture
```

### Lifetime Summary

With `--request-timing --rolling`, read the top-level `lifetime_summary`
to include completed exchanges that have already left the window. This
means **since this capture started**, not before attachment or across
restarts. It covers only verified pairs. Incomplete uploads, outstanding
requests and interim responses are not extra samples. A conflict or
sequence discontinuity excludes the whole socket, including its history.
Always check `incomplete` and `timing_summary.coverage` first.

| Question | Field under `lifetime_summary` |
| --- | --- |
| How many completions were observed? | `completed_requests`, including retired pairs |
| Where is P95 of the final response wait? | `metrics.final_ttfb_ns.p95_range_ns` |
| Which request was slowest? | `metrics.total_ns.slowest` |
| How many DELETE requests completed? | `by_method.DELETE.completed_requests` |
| What is their P99 interval? | `by_method.DELETE.total_ns.p99_range_ns` |

Counts and maxima are exact for the included samples. Each metric has
`samples` and **inclusive** `p50_range_ns`, `p95_range_ns` and
`p99_range_ns` bounds, not point estimates. The nearest rank selects a
bin after combining counts, never an average of socket percentiles.
When the rank is the maximum, both bounds are the actual maximum. No
samples means null bounds and a null slowest record. Per-method lifetime
distributions cover total latency only. Exact per-status groups and phase
attribution still describe the retained window in `timing_summary`.

For a lifetime maximum, match `socket_cookie`, then subtract the row's
`first_transaction_index` from `slowest.socket_transaction_index`.
A negative result means the detail has already retired. Do not use that
original socket index as a subscript in the returned array. Ties prefer
the lowest numeric cookie and then the earliest position on that socket.

Each socket has seven method histograms and seven metric histograms
(five phases, reuse idle and total). The first eight bins are 64 ns
wide, then widths double every four bins; bin 127 is open-ended. The
observer retains only counts and the exact maximum locator per histogram.
The two 64-entry maps have **513 KiB of value storage** in rolling mode
(128 x 4,104 bytes), excluding map overhead and per-CPU scratch space.
Memory does not grow with the number of retired requests.

The [Linux Caddy comparison](fixtures/gewyvern_http_lifetime_linux_x86_64_20261212.json)
repeats the rolling test above and deliberately delays request headers
on one connection, cycling through all seven methods. The client brackets
each latency between the hold and its write/read time. The test checks
P50/P95/P99 intervals against these independent bounds and locates a slow
DELETE 503 at socket index 5 even after the window has advanced to 104.
These delays are test inputs, not a Caddy performance benchmark.

### Rolling Overhead

On one Linux x86_64 host, the [release-profile Caddy benchmark](fixtures/gewyvern_http_spans_linux_x86_64_20261212.json)
used eight client sockets in an isolated loopback network. Each sent one
GET at a time and verified a small, fixed 200 response. Each mode ran once
in each position across four rounds. Each run excluded 512 warm-up requests
per socket, then timed 262,144 requests. These are medians of the four
per-run measurements, not pooled percentiles or performance guarantees.

| Observer | Requests/s | CPU us/request | Client P50 us | P95 us | P99 us |
| --- | ---: | ---: | ---: | ---: | ---: |
| None | 70,070 | 76.86 | 72.99 | 290.33 | 744.05 |
| First status only | 70,909 | 77.13 | 73.55 | 287.23 | 719.39 |
| Timing, already full | 69,256 | 78.07 | 75.18 | 294.89 | 735.39 |
| Rolling timing | 63,819 | 85.44 | 83.34 | 313.23 | 766.72 |

Only rolling timing measured every exchange. The default observer verifies
one prefix per socket. Ordinary request timing exhausted all eight slots
during warm-up, retained 64 samples in total and exited 3 as expected.
Neither is a full-coverage substitute. Relative to the no-observer medians,
rolling reduced throughput by 8.9% and increased CPU per request by 11.2%.
Comparing each rolling run with the control in its own round, throughput
fell by 3.7% to 10.9% and extra CPU ranged from 8.43 to 9.04 us/request.
The median does not establish a sub-10% overhead bound.

CPU is the sum of client, Caddy and CLI process CPU clocks divided by
measured requests. It includes work charged to the peers, not all host
activity and not an isolated BPF instruction cost. Timing excludes
attachment, socket teardown and CLI report generation. The client measured
write to complete reply, not the CLI's header or body phases.

**Before and after.** The [per-byte baseline](fixtures/gewyvern_http_load_linux_x86_64_20261212.json)
and [batched reads](fixtures/gewyvern_http_read_window_linux_x86_64_20261212.json)
used the same load-test source and Caddy binary. No-observer throughput
changed between campaigns, so compare each build against its own control.

| Rolling vs. its control | Throughput loss | Extra CPU us/request | Median rolling time to ready |
| --- | ---: | ---: | ---: |
| One read per metadata byte | 17.0% | 16.61 | 713 ms |
| Up to 32 bytes per read | 13.1% | 9.54 | 446 ms |
| Batched parsing, inline reader (intermediate) | 11.4% | 8.35 | 1,199 ms |
| Batched parsing, out-of-line reader | 8.9% | 8.58 | 760 ms |

The final run recovered some startup time, but still started more slowly
than the read-only optimization. The no-observer median moved from
139,467 requests/s in that earlier run to 70,070 in the final one. Do
not infer an absolute throughput gain or a precise cost of inlining
from these separate campaigns.

**Parser cost.** Separate instrumented runs alternated the earlier
32-byte reader and the span parser in A/B/B/A order. Each run included
266,240 verified exchanges. The parser used 89 callbacks per request
instead of 244. Average loop time excluding retirement fell from 5.85
to 4.25 us/request. These are nested elapsed times, not CPU clocks.
The probe preceded the final change to keep the read helper out of line
for faster verification. The release build has no profiling counters.

**Longer run.** On a single rolling attachment, 24 windows shared the same
eight sockets. The client sorted latencies between windows. In 97.91 s
of measured time it completed 6,291,456 requests (64,255/s). Including
the single warm-up, the CLI counted all 6,295,552 completions and exited 0.
All 48 CLI RSS snapshots read 5,924 KiB; this excludes kernel maps and does
not rule out short-lived peaks or leakage over longer periods.

Window P99 ranged from 540 to 895 us (median 760 us). No client cgroup
throttling was recorded. The earlier baseline peaked at 1,105 us; a
single repeat cannot establish the cause of that spike or rule it out.

To reproduce, build the **release** integration test on the isolated Linux
host with Caddy and the same BPF prerequisites. Set `TEST_EXE` to the
absolute path of the test executable printed by Cargo, not the CLI.

```sh
cargo test --locked --release --all-features -p gewyvern --test production_capture_linux_tdd --no-run
base=$(mktemp -d /tmp/gw-hload.XXXXXXXX)
sudo GEWY_HTTP_LOAD_OUT="$base/run" "${TEST_EXE:?set TEST_EXE}" \
  --ignored --exact http_status::packages::load::production_http_load --nocapture
```

### Phase Durations

Each `--request-timing` transaction contains client-side durations in
nanoseconds, not absolute timestamps. Follow one exchange in this order:

| Field | From | To |
| --- | --- | --- |
| `reuse_idle_ns` | End of the previous final response | First byte of this request |
| `request_headers_ns` | First method byte | Blank line ending request headers |
| `request_body_ns` | End of request headers | Complete request, including any chunk trailers |
| `final_ttfb_ns` | Complete request | First byte of the final response, not a 100 or 103 |
| `response_headers_ns` | First byte of the final response | Blank line ending its headers |
| `response_body_ns` | End of final headers | End of the framed response or the required server FIN |

Exclude `reuse_idle_ns` when adding up the duration of a request. It is
`null` on the first request and when the next request starts before the
prior response ends. A bodyless message takes zero body time. A chunked
terminator or a delayed FIN can take time even with zero payload bytes.
Waiting for 100 Continue after the request headers counts as upload time.
An unfinished response has null status, TTFB and both response durations;
the completed request's own durations remain available.

In the [Linux phase comparison](fixtures/gewyvern_http_phases_linux_x86_64_20261212.json),
one Caddy connection returned 200, 203 and 404. For the second request the
client paused separately between exchanges, mid-upload, before the upstream
responded and mid-response. One run measured 80.4, 89.0, 92.1 and 86.5 ms
respectively, all inside independently measured client bounds. These are
deliberate delays, not a performance benchmark. Reproduce them with the
timing and close-delimited tests.

### Slow Request Summary

`--request-timing` also returns a top-level `timing_summary`. Start with
`timing_summary.metrics.total_ns.slowest`. Match its `socket_cookie` string
to an entry in `connections`, then read `transactions[transaction_index]`
(zero-based) to see where that request spent its time. Each phase also has
its own slowest request, which can be different. Ties use the lowest numeric
cookie, then the earliest transaction index. No paths, headers or bodies
are needed to locate a request.

- `completed_requests` includes fully framed error responses. Completed
  exchanges still count if capture later ends incomplete (exit 3). Check
  `pending_requests` and `unfinished_uploads` separately: neither is a
  zero-latency sample. The summary describes observed completions only.
- `total_ns` adds the five non-idle durations **per request** before ranking.
  Do not add phase percentiles. `reuse_idle_ns` has its own sample count:
  first and overlapping requests have no idle interval.
- Each metric reports `samples`, `p50_ns`, `p95_ns`, `p99_ns` and `slowest`.
  Nearest rank selects item `ceil(samples * p / 100)` in ascending order
  (one-based), including true zeroes. With no samples, all three percentiles
  and the locator are null. For fewer than 100 samples P99 is the maximum.

In [two Linux runs](fixtures/gewyvern_http_aggregate_linux_x86_64_20261212.json)
through Caddy, each with 128 POSTs on 16 connections, the first run's total
P50/P95/P99 were 5.68/33.69/60.80 ms. Both runs identified the same 503:
the sixth request on the ninth connection. In the first run it took 131.16 ms
including 124.65 ms waiting for the final response. A 220.11 ms reuse gap
on another connection did not increase request latency.

The timing test below deliberately pauses the client and upstream. It checks
each observation and each percentile against independently measured client
bounds, not exact clock equality. For response headers the client can only
bound the interval from above: the entire header may arrive before the
client runs. The fixture substitutes client socket ordinals for cookies.

### Method and Status Groups

Use the same `--request-timing` report. Select a group under
`timing_summary`, then read its `completed_requests` and `metrics`:

| Question | Group path |
| --- | --- |
| Are POSTs slower than GETs? | `by_method.POST` versus `by_method.GET` |
| How slow are all server errors? | `by_status_class["5xx"]` |
| Which request took longest among all 503s? | `by_status["503"]` |
| Are POST failures slower than successful POSTs? | `by_method.POST.by_status_class["5xx"]` versus `by_method.POST.by_status_class["2xx"]` |
| Which POST returned the slowest 503? | `by_method.POST.by_status["503"]` |

For example, `timing_summary.by_method.POST.by_status["503"].metrics.total_ns`
contains the sample count, percentiles and slowest locator. Compare
`final_ttfb_ns` and `response_body_ns` in the same group's metrics to
separate waiting for a reply from receiving its body. A locator's
`transaction_index` always refers to the **original** connection, not a
filtered list. Different phases may identify different requests.

Only groups with completed final responses appear. An interim 100 or 103
never creates a group. Counts across methods, codes and classes overlap;
do not add them together. Each group ranks its own raw observations,
including zero upload time on a bodyless GET. Pending and unfinished
counts remain at the top level.

[Two mixed Caddy runs](fixtures/gewyvern_http_groups_linux_x86_64_20261212.json)
each used 64 sockets with eight interleaved requests per socket. In the
first run, POST 5xx had a total P99 of 65.95 ms (128 samples), compared
with 41.92 ms for POST 503 (100 samples). Both located the same 146.28 ms
POST 503, but the 28 POST 500 responses changed the tail. These are
controlled delays. The timing test verifies all seven metrics in all
21 views against the client and saves the total latency comparisons in
`groups.json` separately from the original `aggregate.json`.

### Phase Attribution

Read `phase_attribution` beside `metrics` in any group or at the top of
`timing_summary`. For example, to investigate a slow POST 2xx use
`timing_summary.by_method.POST.by_status_class["2xx"].phase_attribution`.

**Observed time.** `observed.slowest` covers the exact request located by
`metrics.total_ns.slowest`, with the same cookie/index tie break.
`observed.p95_tail` covers every completed request whose **total** is at
least the group's `metrics.total_ns.p95_ns`, including all ties. Each
reports `samples`, `sum_total_ns` and `phase_sums` for the same five
non-idle phases. These are sums over actual requests, not ratios of phase
percentiles. The tail can be a single request or even the entire group.
This is a relative ranking, not a latency objective or a timeout.

**Inference.** `inference.slowest_phase` and `inference.p95_tail_phase`
name a duration field only if it accounts for **more than half** the
corresponding observed time. The tail is weighted by duration, not by
number of requests. A field is null for a split, exactly half, or zero
total time. The entire attribution is null if there are no completions
or the sums cannot be represented.

An upload interval (`request_body_ns`) can include waiting for 100 Continue.
`final_ttfb_ns` is the wait between request completion and the first byte
of the final response, not a measurement of server CPU time.
`response_body_ns` includes framing and may include waiting for FIN.
These observations alone cannot assign fault to the client, network,
proxy or upstream service.

**Incomplete captures.** Check the report's `incomplete` flag even when
`pending_requests` is zero. A TCP sequence fault withholds the affected
socket's transactions entirely. In timing mode a `sequence_discontinuity`
row includes `sequence_context.client` (request direction) or
`sequence_context.server` (response direction) for each affected side.
It records the first rejected segment's signed `delta_from_expected`,
`payload_octets`, `tcp_flags` and `previous_close_flags` (prior FIN/RST
bits), not absolute sequence numbers or payload bytes. An overlap or gap
at the observer does not by itself prove a retransmission or packet loss.

**Linux evidence.** [Two final Caddy runs](fixtures/gewyvern_http_attribution_linux_x86_64_20261212.json)
each exercised 128 requests on 16 connections. The client independently
isolated the slowest member and the P95 tail using non-overlapping bounds
at each cutoff. The first run measured:

| Controlled case | Slowest total | Dominant phase on that request | Share of time in that phase across the two tail requests |
| --- | ---: | --- | ---: |
| POST 200, delayed upload | 130.81 ms | Request body, 130.10 ms | 99.3% |
| GET 201, delayed first byte | 175.91 ms | Final TTFB, 175.52 ms | 99.8% |
| GET 503, delayed body suffix | 231.81 ms | Response body, 226.42 ms | 96.8% |
| POST 500, split delay | 272.98 ms | None | No majority |

The timing test below checks all 17 populations and saves the overall
and method/class comparisons in `attribution.json`. The fixture also
records an earlier, separate mixed test with 512 client completions but
504 counted requests. One socket was withheld (exit 3); that build did
not yet record the direction or offset. Its cause is unknown. A later
[continuity test](#request-segment-repeats) reproduced the same count
with independent TCP evidence.

### Timing Sample Coverage

With 2.8.4 or later, check `timing_summary.coverage` **before**
interpreting a percentile. The object describes the whole capture, not a
subset selected by method or status. For example, a capture with 63 valid
eight-request streams and one withheld socket could report:

```json
{
  "incomplete": true,
  "reported_connections": 64,
  "connections_with_samples": 63,
  "connections_without_samples": 1,
  "by_outcome": {"framed": 63, "sequence_discontinuity": 1},
  "nonzero_counters": {}
}
```

Here 504 completions can contribute to latency even when `pending_requests`
is zero. The CLI does **not** know how many requests the withheld socket
carried. A socket with a completed exchange followed by a pending request
counts once under `connections_with_samples`, and its final outcome still
appears in `by_outcome`. The two connection counts sum to the number of
reported rows, not the number of connections attempted by the client.

`incomplete` is the original capture flag. Even when every reported row
contributes samples, an admission failure may have prevented another socket
from appearing at all. `nonzero_counters` preserves the nonzero values from
the top-level counters. Do not add admission failures and payload packet
counts or convert them to missing requests. An empty capture has no samples,
not a measured latency of zero.

**Linux capacity check.** [Two runs against Caddy 2.6.2](fixtures/gewyvern_http_coverage_linux_x86_64_20261212.json)
gave identical normalized reports. Each row used a fresh observer on an
isolated loopback network. These are workspace CLI results, not package tests.

| Client workload | Client replies | CLI samples | CLI exit |
| --- | ---: | ---: | ---: |
| 64 sockets, including a 404 after reusing the first socket | 65 | 65 | 0 |
| Same workload plus three 503s on a 65th socket before reuse | 68 | 65 | 3 |
| Fresh observer, two sockets including three 503s and the reused 404 | 5 | 5 | 0 |
| Completed 404, then a 200 before the next POST body was sent | 2 | 1 | 3 |

At capacity, all 64 reported sockets supplied samples, including the reused
404. The extra connection never appeared. Its three 503s produced no status
group. The two admission failures and six unanchored payload packets were
not eight missing requests. Only the separate client record establishes the
three-reply difference. All three 503s counted with a fresh observer.

In an earlier run, one 200 was unmatched with all counters at zero. The
client had formatted the POST directly onto the socket, allowing separate
header and body writes. The capacity control now buffers the complete POST
before writing. The last row deliberately withholds the body; it verifies
early-response handling, not the cause of that earlier observation.

```sh
base=$(mktemp -d /tmp/gw-coverage.XXXXXXXX)
sudo GEWY_HTTP_COVERAGE_OUT="$base/run" \
  "${TEST_EXE:?set TEST_EXE}" --ignored --exact \
  http_status::packages::coverage::production_http_coverage --nocapture
```

Require a successful test exit and `run/summary.json`. The test compares
the client and CLI by socket cookie and transaction order. Keep the raw
per-connection files private.

### Request Segment Repeats

In `--request-timing`, a connection can include a positive
`repeated_request_segments` count. This is a count of repeated outbound
TCP ranges, not HTTP retries. A new HTTP request consumes new sequence
space and still gets its own transaction.

Only an exact repeat of the immediately preceding client segment qualifies:
ACK with optional PSH, same start and length, ending one request without
crossing from an earlier request. The local TCP socket must still have
that entire range outstanding and its send frontier must agree with the
observer. GeWyvern keeps the first completion time, counts no extra body
bytes and does not restart an idle timer. It compares sequence ranges, not
payload contents. No copy or fingerprint of request data is retained.
Partial overlaps, gaps, data after close, unsupported flags, unavailable
sender state and repeated response payloads do not get this exception.

The [Linux continuity comparison](fixtures/gewyvern_http_continuity_linux_x86_64_20261212.json)
uses one isolated network namespace, fresh Caddy and CLI processes per
round, and 64 connections with eight GET/POST exchanges each. Only the
test uses tcpdump (54-byte loopback headers), TCP_INFO and, in separate
controls, tc. The production command does not need those utilities.
The client records socket cookies and ports for local correlation; the
published evidence uses zero-based socket and transaction indexes.

To repeat with the same Linux prerequisites as the timing test below:

```sh
base=$(mktemp -d /tmp/gw-continuity.XXXXXXXX)
sudo GEWY_HTTP_CONTINUITY_OUT="$base/natural" GEWY_HTTP_ROUNDS=24 \
  "${TEST_EXE:?set TEST_EXE}" --ignored --exact \
  http_status::packages::continuity::production_http_continuity --nocapture
```

Use a fresh output directory for each control, adding
`GEWY_HTTP_CONTROL=body` or `GEWY_HTTP_CONTROL=header` and setting
`GEWY_HTTP_ROUNDS=2`. The control delays ACKs on one connection after
the handshake. It fails if the expected repeat does not occur. Inspect
`rounds.json` for all exits and `trace-summary.json` for the independent
comparison. Keep the temporary packet headers private.

### Keep-Alive Reuse

With `--request-timing`, inspect `open_state.phases` at capture stop. For
example, a connection that has finished two exchanges and has seen no
HTTP payload for 100 ms can include:

```json
{"outcome":"framed","open_state":{"phases":["idle"],"quiet_ns":100000000}}
```

| Phase | What was observed | What to check next |
| --- | --- | --- |
| `idle` | All observed exchanges completed. Neither side sent FIN or RST. | Normal between requests. No pending signal; the socket alone does not cause exit 3. |
| `awaiting_final` | At least one fully sent request still lacks a final response. | Check the first pending transaction and any interim replies. |
| `upload` | Request headers complete; request body or chunk framing incomplete. | See [upload_progress](#interrupted-uploads). |
| `response_body` | Response headers complete; fixed-length or chunked body incomplete. | See [body_progress](#interrupted-response-bodies). |
| `request_headers`, `response_headers` | A start line or header section is incomplete. | Do not infer body length or completion. |
| `awaiting_eof` | A close-delimited response still needs server FIN. | See [close-delimited responses](#close-delimited-responses). |

The phases can overlap on a pipeline. A later upload can be in progress
while an earlier response is arriving. Optional `quiet_ns` measures the
time from the last accepted TCP payload **in either direction** to observer
detach, not time spent in each phase. Pure ACKs do not reset it. It is
omitted if the timestamp cannot be placed in the observation window.
There is no built-in stall threshold: compare with the application's
deadline. No observed FIN or RST does not guarantee future reuse.
Closed, half-closed, unpaired and failed parses do not report `open_state`.

The [Linux reuse comparison](fixtures/gewyvern_http_reuse_linux_x86_64_20261212.json)
read a complete 200 through Caddy before reusing the same client socket.
Stops after a second complete reply, a fully sent POST without a reply,
8,192 of 16,384 upload bytes and 5 of 9 response bytes gave the four
distinct phases above. A fifth control paused at all three unfinished
stages, finished the 203, then read a 404 on the same connection. It was
idle again. In both runs each quiet interval fell within independent
client timing bounds. Run the timing comparison below to repeat.

### Pending Requests

For `--request-timing`, check the connection's optional `pending_signal`
alongside its `outcome`. The signal is evidence about the connection,
not a status for every request in the queue. Pending transactions keep
null `status` and `final_ttfb_ns`. Completed transactions stay visible.

| Outcome | Signal | What was observed |
| --- | --- | --- |
| `awaiting_final` | `open_at_stop` | No FIN or reset by the time capture stopped. |
| `awaiting_final` | `client_fin_only` | Client closed its write side; a response was still possible. |
| `awaiting_final` | `server_fin` | The server ended its stream before all requests got a final response. |
| `awaiting_final` | `client_reset`, `server_reset`, `both_reset` | Reset flags observed in the indicated direction(s); not proof of cancellation intent. |
| `unmatched_response` | `early_final_headers` | A 2xx/3xx response began before upload completion. The ACK covered the request headers but not the complete request. The CLI does not assign a final status or latency sample. |
| `unmatched_response` | `early_error_headers` | A 4xx/5xx response began with an ACK covering the request headers but not the entire upload, before observed upload completion. The error is not assigned to the request. |

In the [early-response control](#timing-sample-coverage), the client read
200 while all 18 declared body bytes were still outstanding. The earlier
404 remained measurable; the second POST contributed one unfinished upload,
not a pending fully sent request. Neither early signal proves how much data
the server application consumed.

The [Linux comparison](fixtures/gewyvern_http_pending_linux_x86_64_20261212.json)
used two requests per controlled socket. After a complete 204, the client
hit an 80 ms read timeout. Keeping the socket open until capture stopped
yielded `open_at_stop`. In a separate run the client read again **without
resending** and received 200 on that socket, with a final TTFB of about
89 ms. A read timeout is local to the caller; use application logs to
confirm it. Neither a FIN nor a reset proves that a timer fired.

Caddy was configured to return 408, 504, 413 after a complete PUT, then
200. These are ordinary framed HTTP responses with timings, not simulations
of a slow upstream. A separate peer started a 413 before upload completion
and produced `early_error_headers` instead. Run the timing test below to
repeat these cases.

### Interrupted Response Bodies

Both `--response-sequence` and `--request-timing` can add a connection-level
`body_progress` object to an incomplete report. It describes the last
unfinished response, not every queued request. `observed_bytes` counts
payload seen at client ingress, **not** bytes read by the application.
It excludes HTTP headers, chunk sizes, delimiters and trailers.

| Framing | Phase | How to interpret the counts |
| --- | --- | --- |
| `content_length` | `data` | `remaining_bytes` is the shortfall against Content-Length. |
| `chunked` | `data` | `observed_bytes` spans all chunks. `chunk_remaining_bytes` is only for the current chunk. The total is unknown. |
| `chunked` | `chunk_size`, `chunk_delimiter`, `trailers` | Still waiting for framing. No remaining length is inferred. |
| `close_delimited` | `awaiting_fin` | Bytes observed before reset or capture stop, with no confirmed server FIN. |

In timing mode, `pending_signal` also reports the observed socket state for
`partial_response`, `awaiting_eof` and `reset_before_eof`. For example, when
the client resets during the second chunk, the row can include:

```json
{"outcome":"partial_response","pending_signal":"client_reset","body_progress":{"framing":"chunked","phase":"data","observed_bytes":5,"chunk_remaining_bytes":4}}
```

The [Linux comparison](fixtures/gewyvern_http_body_linux_x86_64_20261212.json)
confirmed a 203 header and five of nine declared bytes through Caddy
before the upstream closed. The client saw EOF. The CLI reported
`server_fin` and four bytes missing, not a completed 203. Controlled
peers delivered the same five data bytes before a client reset, a server
reset or a server FIN. The prior 204 stayed visible. In another case the
client timed out reading the second chunk, then read the rest and the
following response without resending: the result was 204, 200, 204.
The 80 ms pause did not shift the second response's first-byte time.
Truncated headers, malformed framing and limit stops do not produce
body counts. The default first-prefix mode is unchanged.

To repeat, run the timing comparison below and the sequence and
close-delimited tests above. Only timing observes both TCP directions.

### Interrupted Uploads

With `--request-timing`, look for `upload_progress` beside `transactions`.
It describes a request with complete headers but an unfinished fixed-length
or chunked body. For example, this client had sent three bytes in one chunk
and two in the next when the server reset the connection:

```json
{"outcome":"partial_request","pending_signal":"server_reset","transactions":[{"method":"GET","interim_statuses":[],"status":204,"reuse_idle_ns":null,"request_headers_ns":4100,"request_body_ns":0,"final_ttfb_ns":120000,"response_headers_ns":7100,"response_body_ns":0}],"upload_progress":{"method":"PATCH","interim_statuses":[100,103],"framing":"chunked","phase":"data","observed_bytes":5,"chunk_remaining_bytes":4}}
```

The byte fields and phases follow the response table above, but count
**client egress**, not bytes the server read. A partial header alone has
no upload counts. Both progress objects can appear on one connection:
an earlier response can still be arriving during a later upload.

An interim reply acknowledging the headers belongs to the upload without
starting a timer. An early 413 can produce `unmatched_response` with
`early_error_headers`; neither the 413 nor a time is assigned to the upload.
After the last request byte, the method and interim replies appear in
`transactions` instead. Only then can final-response timing start.

The [Linux comparison](fixtures/gewyvern_http_upload_linux_x86_64_20261212.json)
sent 8,192 of 16,384 declared bytes through a Caddy reverse proxy. The
upstream verified the header and body prefix. Capture stopped with
`open_at_stop` and no transaction. A controlled peer also tested both reset
directions, half-close and incomplete chunk framing. After a separate
80 ms read timeout the client finished the PATCH and sent a GET on the same
socket. The CLI reported 201 then 204, excluding the pause from PATCH TTFB.

### Additional HTTP Methods

The [Linux method comparison](fixtures/gewyvern_http_methods_linux_x86_64_20261212.json)
used the workspace CLI and Caddy 2.6.2. Caddy selected a different status
by method on **one path**. The client read each response independently and
the CLI paired all six in order:

| Request | Server and CLI status |
| --- | --- |
| PUT, fixed-length upload | 201 |
| PATCH, two data chunks | 409 |
| DELETE, no body | 410 |
| OPTIONS on the same path | 200 |
| HEAD then GET | 404 then 503 |

On another socket, `OPTIONS *` returned 200 with zero length, followed
by GET 404. The client checked each first byte before reading its response.
Its elapsed time from before the pipeline write is an **upper bound** on
the CLI interval, not a second measurement of server processing time.

A controlled peer split PATCH inside the method name and followed it with
`OPTIONS *` and GET. A PUT received 100 and 103 before a 60 ms hold;
the final 201, not either interim, ended the timer. A 413 starting before
PATCH upload completion produced `unmatched_response` with null status
and time. The earlier unsupported `OPTIONS *` control is replaced by
negative cases for `GET *`, `OPTIONS */bad`, `OPTION`, `DELETES` and
lowercase `patch`. No new request content is exported.

Repeat the full timing comparison with the same isolated prerequisites as above:

```sh
base=$(mktemp -d /tmp/gw-htime.XXXXXXXX)
sudo GEWY_HTTP_TIMING_OUT="$base/run" "${TEST_EXE:?set TEST_EXE}" \
  --ignored --exact http_status::packages::timing::production_http_timing --nocapture
```

## Package Comparison

The [December 12 comparison](fixtures/gewyvern_http_status_ci108_linux_x86_64_20261212.json)
used the verified CI #108 DEB and RPM binaries and a workspace build on
Linux x86_64, kernel `7.0.0-48-generic`. Two fresh runs produced identical
redacted summaries. Each used 13 scoped connections per product, plus
an outside-cgroup control. This observer uses the embedded TCP program,
not a protocol registry entry.

| Independent client observation | CLI result |
| --- | --- |
| Caddy 2.6.2 returned 200, 404 and 503 on separate connections. The response bodies began with an HTTP-looking 599. | Each status matched the first line. No 599 row. |
| The same client socket received 200, 503, 404 in sequence. A second socket received 503, 200. | One row per socket: 200 and 503, respectively. |
| Controlled peer closed without a response, or sent only `HTTP/1.1 503` (12 bytes) before EOF or reset. | Null status, `incomplete_prefix`, exit 3. A fresh connection in that run still reported 201. |
| Controlled peer sent `HTTP/1.1 502` and the following space (13 bytes) before EOF or reset. | 502, `verified_prefix`, exit 0, even without a complete status line. |
| A 200 response delivered only 5 of 80 declared body bytes. A different socket received 103 followed by 503. | 200 and 103. Neither body completion nor the final status was checked by the observer. |

**Exit 0 means the prefix check completed, not that a request succeeded.**
Use the client's result for the final response and body length. The test
checked every CLI row against the client's socket cookie and port. The raw
report includes those identifiers and a cgroup path. The redacted comparison
omits them. The test checks the JSON field set and looks for planted path,
header and body markers in JSON and stderr; it does not audit the server logs.

### Reproduce

Use the [verified package extraction steps](live-mdns.md#check-both-package-payloads)
with a trusted private parent, the exact test executable from Cargo and
the two pinned **CLI** digests. The test creates its own network namespace,
brings up only its loopback interface and launches a non-root Caddy with
its admin endpoint disabled. It needs iproute2, setpriv, Caddy and the
capture prerequisites above. No host package installation is involved.

```sh
base=$(mktemp -d /tmp/gw-http.XXXXXXXX)
sudo GEWY_HTTP_OUT="$base/run" GEWY_HTTP_PACKAGES="${PAYLOADS:?set PAYLOADS}" \
  GEWY_HTTP_DEB_SHA256="${DEB_CLI_SHA256:?set DEB_CLI_SHA256}" \
  GEWY_HTTP_RPM_SHA256="${RPM_CLI_SHA256:?set RPM_CLI_SHA256}" \
  "${TEST_EXE:?set TEST_EXE}" --ignored --exact http_status::packages::packaged_cli_http --nocapture
```

Require a successful test exit and the top-level `run/summary.json`. Individual
incomplete-prefix runs are required to exit 3, with zero capture-error counters.
