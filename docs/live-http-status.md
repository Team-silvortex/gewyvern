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
It skips a decimal Content-Length or, in the workspace after 2.8.2, a single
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

In the workspace after 2.8.2, both sequence and timing modes can confirm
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

To answer **which request got this status?**, use the workspace CLI after
2.8.2 and select `--request-timing` **instead of** `--response-sequence`.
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
{"method":"POST","interim_statuses":[100,103],"status":201,"final_ttfb_ns":62000000}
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
- A pending request has null `status` and `final_ttfb_ns`. Check the connection
  outcome: `awaiting_final`, `awaiting_eof`, `reset_before_eof`,
  `partial_request`, `partial_response` and
  `unmatched_response` all make the run incomplete (exit 3). Earlier verified
  transactions can remain visible. Missing directions, sequence gaps and
  conflicting observations suppress pairing for the affected socket.

The timing mode holds **8 frames per direction per socket**, including
interim responses, with **2,048 steps per segment**. Both original modes
are unchanged. The same metadata and body limits as sequence mode apply.
There is no CONNECT, protocol switch, HTTPS or request matching by URL.

**Linux evidence.** The [timing comparison](fixtures/gewyvern_http_timing_linux_x86_64_20261212.json)
sent five requests to Caddy in one write. The client and CLI agreed on
GET 200, HEAD 404, POST 503, HEAD 200, GET 404. A separate peer held the
final response for 60 ms after 100 and 103, then sent only its first byte
until the client acknowledged receipt. The measured interval was bounded
by that hold and the client's first-byte observation. A counterexample
sent the first byte of a 413 before upload completion and the rest after:
no final status or timing was assigned. The test also checks stream limits,
truncation, an extra final response and recovery on a fresh socket.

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
