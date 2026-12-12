# Protocol Capability Map

**2.7.9 baseline, for review at 2.10.0.** The [registry](book/reference-protocol-surface.md)
has 70 canonical families and 363 package entries. Registry presence means a
package can be selected. It does not mean the installed CLI decodes that
protocol from live traffic.

Start with the question you want to answer:

| Question | Evidence currently indexed | Boundary |
| --- | --- | --- |
| What can the CLI identify on a TCP connection? | Ten scoped commands: [HTTP/1.1](live-http-status.md), [HTTP/2](live-http2.md), [Redis RESP2](live-redis-resp.md), [PostgreSQL](live-postgres.md), [Memcached binary](live-memcached.md), [MySQL Classic](live-mysql.md), [MQTT 3.1.1](live-mqtt.md), [Core NATS](live-nats.md), [DNS/TCP](live-dns-tcp.md), [SMTP DATA](live-smtp.md). | Nine families: both HTTP commands map to `http`. These are bounded plaintext Linux observations, not complete decoders or encrypted-session support. |
| For which UDP protocols were product observations compared with a real peer? | [Direct UDP capture](live-udp-capture.md): DNS over IPv4/IPv6; NTP, SNMP, STUN and [Avahi mDNS startup and ordinary lookup](live-mdns.md) over IPv4; [DHCPv6 client exchanges](book/reference-dhcpv6-surface.md) over IPv6. | Six families. Packet exports include at most the first 128 payload bytes. An mDNS announcement does not prove a local query. DHCPv6 transaction matching does not prove the server's lease decision. |
| Which other real peers have evidence, but no dedicated product observer indexed here? | FTP, LDAP, POP3 and RTSP. | Four families tested through validation tooling. Do not advertise the lab procedure as a shipped command. |
| What can the runtime recognize from prepared inputs? | TLS ClientHello/Alert, QUIC Retry/Close, SSH channel/authentication, [DHCPv4 lease message types](book/reference-dhcp-lease-surface.md), [DHCPv6 client exchanges](book/reference-dhcpv6-surface.md), and [mDNS](book/reference-mdns-surface.md), [LLMNR](book/reference-llmnr-surface.md) and [NBNS](book/reference-nbns-surface.md) header signals. | Eight families indexed at fixture level. This shows how inputs are interpreted, not live detection, successful name resolution, lease installation or decryption. |
| What about the other 46 families? | Each is listed by canonical name in `needs_audit`. | Evidence has not been classified here. This is neither proof of live support nor a claim that these families lack tests. |

The [machine-readable map](../project/status/protocol-capability-map.json)
indexes each observation, its limit, and the dated Linux result or fixture test. It is an
evidence index, not a second maturity score. A family may have multiple
routes; count distinct family names, not records, aliases or CLI switches.

The 2.8.1 development checkpoint adds evidence to the existing DHCPv6 UDP
route, not a new decoder or a new family. The [operator reference](book/reference-dhcpv6-surface.md)
explains when a Reply can qualify Renew; the [Linux runbook](live-dhcpv6-qualification.md)
records the overlapping and settled socket-reuse controls.
The CI #108 DEB/RPM comparisons repeat the existing
[mDNS](live-mdns.md#package-comparison), [DNS UDP/TCP](live-dns-tcp.md#package-comparison),
[SNMP read](live-snmp.md) and [HTTP/1.1](live-http-status.md#package-comparison)
routes with package payloads. They do not add new protocol families.
The 2.8.2 [HTTP/1.1 response sequence](live-http-status.md#response-sequence)
option covers multiple framed statuses per socket, interim and truncated
responses and the 32-status limit. The new [SNMP counters](live-snmp.md)
separate error responses from exception bindings. Both have workspace
evidence, not CI #108 package coverage.
The [chunked response comparison](live-http-status.md#chunked-responses)
uses workspace builds of the 2.8.3 changes. It checks real Caddy data chunks,
trailers and the next response on the same connection, without adding a
new command or protocol family.
The [HTTP/1.1 request timing comparison](live-http-status.md#request-timing)
adds opt-in bidirectional evidence on the same route: pipelined requests,
interim responses and client-observed time to the final response. The
[phase comparison](live-http-status.md#phase-durations) separates reuse
idle time, request headers and upload, final TTFB, response headers and
body completion. An overlapping request has no idle interval. The
[slow request summary](live-http-status.md#slow-request-summary) ranks
completed exchanges by phase and total (P50/P95/P99) and locates the
slowest by socket and request index. Idle gaps are ranked separately.
The 2.8.4 [sample coverage](live-http-status.md#timing-sample-coverage)
summary separates reported sockets with no completed samples from capture
counters. Neither signal gives a count of missing HTTP requests. The
[Linux capacity comparison](fixtures/gewyvern_http_coverage_linux_x86_64_20261212.json)
checks the 65th socket, reuse at capacity, fresh capture and an early 200
that must not enter latency statistics.
The separate [per-socket frame check](live-http-status.md#per-socket-frame-limit)
verifies that the first eight exchanges retain their times and original
slots. Interim responses consume only response slots. For long-lived
connections, the [rolling window](live-http-status.md#rolling-window)
keeps the newest exchanges instead and counts retired pairs separately.
Only retained samples contribute to exact window percentiles. The separate
[lifetime summary](live-http-status.md#lifetime-summary) includes retired
completions, with bounded P50/P95/P99 intervals and exact maxima by phase
and total, plus total latency by method. The workspace
[lifetime status breakdown](live-http-status.md#lifetime-status-breakdown)
counts each verified final code and reports total latency by status
class, even when only successful replies remain in the window.
The [mixed-status load test](live-http-status.md#mixed-status-load)
compares that change against 2.8.4 rolling capture and no observer,
checking counts as well as the cost per request.
The [field parsing comparison](live-http-status.md#field-parsing-cost)
keeps status accounting enabled on both sides and tests header boundaries
across writes. The [rolling stage profile](live-http-status.md#rolling-stage-costs)
separates window refills, parsing loop work, retirement and lifetime
statistics, with an uninstrumented CLI control. The
[status-line comparison](live-http-status.md#status-line-batching)
checks the reduction in response callbacks against split writes, read
boundaries and a separate comparison of the two uninstrumented CLIs.
The [Content-Length comparison](live-http-status.md#content-length-batching)
checks the same 23 boundary cases on both builds, including the order
of size, syntax and framing errors.
The earlier [Caddy load comparison](live-http-status.md#rolling-overhead)
contrasts that continuous work with no observer, first-status capture and
timing that has already reached its limit during warm-up. It includes
before/after measurements for batched reads and metadata parsing. The
checks cover split versions, transaction boundaries and the distinct
per-segment and per-frame budgets.
[Method and status groups](live-http-status.md#method-and-status-groups)
rank the same metrics by method, exact final status and status class,
both independently and in combination.
[Phase attribution](live-http-status.md#phase-attribution) compares the
slowest request with the group's P95 tail. It distinguishes recorded
phase durations from an inferred majority share, not a root cause.
[Request segment repeats](live-http-status.md#request-segment-repeats)
are counted separately when the client TCP state confirms the exact
outstanding request-ending range. The
[method comparison](live-http-status.md#additional-http-methods) extends
GET, HEAD and POST to PUT, PATCH, DELETE and OPTIONS (path or `*`).
The [interrupted-upload comparison](live-http-status.md#interrupted-uploads)
keeps request body counts and acknowledged interim replies separate from
completed requests. An early final reply does not start or stop a timer.
The [pending-request comparison](live-http-status.md#pending-requests)
distinguishes observed reset direction, FIN, open waits and early error
headers from completed HTTP 408/504 replies. A socket read timeout or
the reason a client disconnected cannot be inferred from the wire.
The [keep-alive comparison](live-http-status.md#keep-alive-reuse)
distinguishes normal idle reuse from waiting for a reply, an unfinished
upload or a partial response. Quiet time is measured across the connection,
not charged to a particular request.
The [interrupted-body comparison](live-http-status.md#interrupted-response-bodies)
checks payload counts and framing stages in both detailed modes. A
shortfall in a chunk is not a shortfall for the entire response.
The [close-delimited comparison](live-http-status.md#close-delimited-responses)
checks both modes with identical response bytes: a server FIN confirms
the last status, while a reset or a client-only FIN does not.

## Work To 2.10.0

| Window | Deliverable | Acceptance |
| --- | --- | --- |
| 2.7.9 | Audit the first pending group against existing fixtures, starting with common infrastructure protocols. | Record the route actually exercised, or explicitly record that only package evidence was found. No promotion by name or port number. |
| From 2.8.0 | Expand operator-visible breadth. Core NATS now has a scoped CLI flow. DNS now separates a truncated UDP reply from an observed TCP query/response, with TC-only and direct-TCP controls. | For a promoted route, compare one real Linux peer with the formal CLI, include a negative control, state what is observable, and keep message contents out of new semantic reports. A DNS truncation flag alone does not prove TCP fallback. |
| From 2.9.0 | Close gaps in existing rows: version, transport, direction, failure and privacy boundaries. Review encrypted protocols explicitly as metadata-only where appropriate. | Pin reproducible Linux evidence for added claims. Verify unsupported, partial and absent data do not look like success. |
| Before 2.10.0 | Review all canonical families and publish the remaining limits. | Every family has a reviewed disposition, including package-only where justified. Every product claim links to its entry point, an observation, a limit and evidence. No requirement for 70 live decoders. |

For each patch, pick one operator question. If the route already exists, use
the patch to close a meaningful blind spot rather than adding another command.
When evidence changes, update the map and the relevant observer guide; update
the [status tensor](../project/status/catalog.json) only when its own gate changes.
The offline inventory test checks the map against the actual package registry,
the scoped TCP command inventory and the checked-in evidence files.

Run `cargo test --locked --profile lean -p gewyvern --test project_status_inventory_tdd protocol_capability_map`
from a source checkout. The HTTP checks in
[`tests/project_status_inventory/http/`](../tests/project_status_inventory/http/)
load fixtures at test time, not into the executable. Keep framing, transfer
progress and latency diagnostics separate. For an additive change, store the
delta once and replay it against the sequence, timing and EOF reports in
order. Verify the original summary hashes at every step, not only the last one.
