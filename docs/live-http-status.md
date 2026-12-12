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

**Scope.** Client ingress only, IPv4 loopback interface (ifindex 1) and both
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
| Transfer coding, protocol switch (101), or a body without a length | `unsupported_framing`. No attempt to find a new status line after losing the boundary. |
| Duplicate or invalid length | `malformed_frame`. |
| A TCP gap, overlap or concurrent update | `sequence_discontinuity` or `conflicting`; no statuses are trusted for that socket. |

The parser requires CRLF, skips exactly one decimal Content-Length worth of
body bytes, and records a status only after the complete frame. Informational
responses and 204 have no body or length field. A 304 has no body even with
a length field. Any Transfer-Encoding is unsupported. Do not use this mode
for HEAD or CONNECT: ingress alone cannot determine their framing. The map
holds numeric parser state and codes, not request data, reason phrases, field
text or body bytes. It never scans a body for HTTP-looking lines.

Limits: 64 sockets per run, 32 statuses per socket including interim responses,
8 KiB for the status line and headers together, and 16 MiB per declared length.
The shared 512-step budget per segment can be reached earlier (one step per
header byte, one per contiguous body span). A limit or budget stop reports
`limit_reached` or `segment_budget_exhausted`. Any non-`framed` row or
nonzero capture-error counter makes the report incomplete (exit 3). Check
the outcome before using a list: it may contain only the verified prefix.

**Linux evidence.** Two [workspace runs](fixtures/gewyvern_http_sequence_linux_x86_64_20261212.json)
matched each other and reproduced the default cases below. In sequence mode
Caddy returned `[200,503,404]` and `[503,200]` on reused connections. The
observer kept 32 statuses on a 33-response socket, reported the limit and
still observed another connection normally. A controlled peer split a
response across five confirmed cuts, including inside the length digits,
and embedded a complete HTTP-looking 599 in its body: only 200 and 204
were reported. To repeat the comparison, use the same Linux prerequisites
as below with a workspace test binary; no package payloads are needed:

```sh
base=$(mktemp -d /tmp/gw-hseq.XXXXXXXX)
sudo GEWY_HTTP_SEQUENCE_OUT="$base/run" "${TEST_EXE:?set TEST_EXE}" \
  --ignored --exact http_status::packages::sequence::production_http_sequence --nocapture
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
