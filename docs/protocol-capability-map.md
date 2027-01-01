# Protocol Capability Map

**2.7.9 baseline, inventory reviewed at 2.10.0.** The [registry](book/reference-protocol-surface.md)
has 70 canonical families and 363 package entries. Registry presence means a
package can be selected. It does not mean the installed CLI decodes that
protocol from live traffic.

Start with the question you want to answer:

| Question | Evidence currently indexed | Boundary |
| --- | --- | --- |
| What can the CLI identify on a TCP connection? | Ten scoped commands: [HTTP/1.1](live-http-status.md), [HTTP/2](live-http2.md), [Redis RESP2](live-redis-resp.md), [PostgreSQL](live-postgres.md), [Memcached binary](live-memcached.md), [MySQL Classic](live-mysql.md), [MQTT 3.1.1](live-mqtt.md), [Core NATS](live-nats.md), [DNS/TCP](live-dns-tcp.md), [SMTP DATA](live-smtp.md). | Nine families: both HTTP commands map to `http`. These are bounded plaintext Linux observations, not complete decoders or encrypted-session support. |
| For which UDP protocols were product observations compared with a real peer? | [Direct UDP capture](live-udp-capture.md): DNS over IPv4/IPv6; NTP, SNMP, STUN and [Avahi mDNS startup and ordinary lookup](live-mdns.md) over IPv4; [DHCPv6 client exchanges](book/reference-dhcpv6-surface.md) over IPv6; [outbound Syslog](live-syslog.md) over IPv4/IPv6. | Seven families. Packet exports include at most the first 128 payload bytes. An mDNS announcement does not prove a local query. DHCPv6 transaction matching does not prove the server's lease decision. |
| Which other real peers have evidence, but no dedicated product observer indexed here? | FTP, LDAP, POP3 and RTSP. | Four families tested through validation tooling. Do not advertise the lab procedure as a shipped command. |
| What can the runtime recognize from prepared inputs? | [RDP, SMB and S3](#rdp-smb-and-s3-evidence), [Kerberos and RADIUS](#kerberos-and-radius-evidence), [HTTPS, WebSocket and HY2](#https-websocket-and-hy2-evidence), [IMAP, SIP and Syslog](#imap-sip-and-syslog-evidence), [CoAP, SSDP and TFTP](#udp-message-evidence), [IPsec, WireGuard and SOCKS5](#security-and-proxy-evidence), [GTP-U, L2TP and PPTP](#tunnel-session-evidence), [GRE, VXLAN and Geneve](#tunnel-header-evidence), [BGP, OSPF and RIP](#routing-message-evidence), [ARP, ICMP, ICMPv6 and NDP](#link-and-icmp-evidence), [OTLP, gRPC and HTTP/3](#rpc-and-stream-evidence), [GraphQL, Prometheus, Loki and Jaeger](#operations-on-shared-endpoints), [etcd, Consul and Elasticsearch](#http-api-request-evidence), [Kafka, AMQP and ZooKeeper](#broker-and-coordination-evidence), [Cassandra, MongoDB and SQL Server](#database-packet-evidence), TLS ClientHello/Alert, QUIC Retry/Close, SSH channel/authentication, [DHCPv4 lease message types](book/reference-dhcp-lease-surface.md), [DHCPv6 client exchanges](book/reference-dhcpv6-surface.md), and [mDNS](book/reference-mdns-surface.md), [LLMNR](book/reference-llmnr-surface.md) and [NBNS](book/reference-nbns-surface.md) header signals. | Fifty-four families indexed at fixture level. This shows how inputs are interpreted, not live detection, query success, lease installation or decryption. |
| What remains unclassified? | All 70 canonical families have at least one evidence classification. `needs_audit` is empty. | Evidence routes overlap. This is not live coverage of all 70 families or individual verification of all 363 entries. |

The [machine-readable map](../project/status/protocol-capability-map.json)
indexes each observation, its limit, and the dated Linux result or fixture test. It is an
evidence index, not a second maturity score. A family may have multiple
routes; count distinct family names, not records, aliases or CLI switches.

The [status check](project-status-system.md#validation) matches each indexed
report or test to its owning cell. The [saved-report readers](cli-recipes.md#read-saved-reports)
have a separate inventory. All 14 support [client completion checks](cli-recipes.md#compare-client-completions)
on suitable saved inputs. Replaying a synthetic example does not qualify
another Linux route.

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
and total, plus total latency by method. The 2.8.5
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

## RDP, SMB and S3 Evidence

The [offline cases](../tests/protocol_runtime_cases/remote_storage_protocol_runtime_ir_tdd.rs) use
synthetic TCP facts with the shipped package bindings and replay the exported
JSON. Route-only context or a response in isolation cannot qualify an operation.

| Family | What qualifies | Not established |
| --- | --- | --- |
| [RDP](book/reference-rdp-surface.md) | X.224 request and matching confirm, disconnect or negotiation failure; separately, two directions of MCS data on one channel. | User denial, successful login or an interactive desktop. |
| [SMB](book/reference-smb-surface.md) | A single synchronous SMB2 negotiate, session setup or tree connect command followed by a zero-status response with the same command and full MessageId. | Negotiated dialect, user identity or share access. |
| [S3](book/reference-s3-surface.md) | HTTP/1.1 service-root GET or an object GET, HEAD, PUT or DELETE on an AWS-shaped endpoint followed by a final status. | Service identity, authorization or successful object access. A 404 still completes the exchange. |

See [predicates, bounds and pairing](dsl-reference.md#rdp-smb-and-s3-observations).
No live observer, TCP reassembly or decryption is implied.

## Kerberos and RADIUS Evidence

The [offline cases](../tests/protocol_runtime_cases/identity_udp_protocol_runtime_ir_tdd.rs)
exercise six packaged UDP entries and replay the resulting JSON. The CLI
can show individual stages without a qualified exchange. A port, a first
byte or an isolated response is insufficient.

| Family | What qualifies | Limit |
| --- | --- | --- |
| [Kerberos](book/reference-kerberos-surface.md) | An AS request followed by AS-REP or KRB-ERROR, or a TGS request followed by TGS-REP. Check version 5 and DER envelope structure. | One outstanding request per socket and port pair. No nonce verification, ticket validation or proof of denial. |
| [RADIUS](book/reference-radius-surface.md) | Access-Request and an Accept, Reject or Challenge on the same socket with the same Identifier. Check declared packet and attribute boundaries. | An unresolved Identifier reuse is ambiguous. No authenticator verification, final access or factor inference. |

See [framing, pairing and limits](dsl-reference.md#kerberos-and-radius-observations).
Only synthetic envelopes were used. Neither entry family adds a live
observer or establishes peer identity.

## HTTPS, WebSocket and HY2 Evidence

The [offline cases](../tests/protocol_runtime_cases/web_evidence_protocol_runtime_ir_tdd.rs)
exercise ten packaged entries with prepared facts and JSON replay.
A TCP connection, route or generic pair of QUIC streams does not identify
an application protocol.

| Family | What qualifies | Limit |
| --- | --- | --- |
| [HTTPS](book/reference-https-connect-surface.md) | ClientHello on TCP/443 with a framed ALPN offer of h2 or http/1.1. | Client intent only. No server selection, completed TLS handshake or HTTP request. |
| [WebSocket](book/reference-websocket-surface.md) | HTTP/1.1 Upgrade and challenge-matched 101 on one socket; independent text, binary and close frame candidates on TCP/80. | No stream reassembly, extensions, payload inspection or inference of successful shutdown. |
| [HY2](book/reference-hy2-surface.md) | Redacted HTTP/3 request and 233 response on one stream. TCP and UDP require additional correlated relay headers. Close entries require a later peer close. | Decoded synthetic QUIC only. No credential checks, decryption, identity, forwarding or delivery proof. |

See [framing and correlation rules](dsl-reference.md#https-websocket-and-hy2-observations).
The CLI demos are synthetic and do not extend the live observer list.

## IMAP, SIP and Syslog Evidence

The [offline cases](../tests/protocol_runtime_cases/message_frame_protocol_runtime_ir_tdd.rs)
exercise all eleven packaged entries with synthetic packet facts and JSON
replay. None qualifies on a route, port or short magic prefix alone.

| Family | What qualifies | Limit |
| --- | --- | --- |
| [IMAP](book/reference-imap-surface.md) | Greeting, LOGIN header and matching tagged OK or NO. SELECT needs its own tagged OK after LOGIN succeeds. | No credential inspection, mailbox contents, stream reassembly or TLS decoding. |
| [SIP](book/reference-sip-surface.md) | REGISTER, INVITE or BYE followed by a transaction-matched 200. Response and failure-class entries can stand alone. | A response stage is not proof of a matching exchange, registration, call or media state. |
| [Syslog](book/reference-syslog-surface.md) | UDP header, one framed TCP message, or a separate ClientHello header candidate on TCP/6514. | Neither TLS establishment nor log delivery is established. |

See [predicate names and bounds](dsl-reference.md#imap-sip-and-syslog-observations).
The separate [Linux Syslog check](live-syslog.md) covers outbound UDP/514 only.

## Saved DNS Observations

The [offline DNS reader](dns-evidence.md) uses the existing UDP/53 export
and TCP frame report. It adds no live protocol coverage. It can locate a
truncated UDP response and reordered TCP candidates without treating either
as proof of a fallback, timeout or successful lookup.

## Saved HTTP/1.1 Observations

The [offline HTTP reader](http-evidence.md) distinguishes status prefixes,
framed response sequences and timed transactions in saved
[`capture-http-status`](live-http-status.md) reports. Only completed timing
records contribute durations. It checks selected saved totals without
reconstructing retired samples. This adds no new live observer or support
for encrypted traffic.

## Saved HTTP/2 Observations

The [offline HTTP/2 reader](http2-evidence.md) checks all four saved
[`capture-http2`](live-http2.md) formats. Repeated stream IDs are scoped
to one socket. Interleaved DATA, a reset, and a peer's grant are different
observations. Only a separate ordered trace can establish overlapping
requests and model sender credit. It adds no live header decoding,
cross-direction clock, encrypted traffic support or stall measurement.

## Saved gRPC Observations

The [offline gRPC reader](grpc-evidence.md) keeps HTTP status, explicit
`grpc-status` and stream resets separate. An independent
`grpc_exchange_trace` supplies gRPC request markers, ordered message
lengths and terminal codes. A saved HTTP/2 report alone cannot establish
an RPC outcome. This does not expand the [gRPC fixture recognizer](book/reference-grpc-surface.md)
or add live header, payload or Protobuf decoding.

## Saved OTLP Observations

The [offline OTLP reader](otlp-evidence.md) correlates separately verified
export markers with a saved HTTP/1.1 timing report, ordered HTTP/2 trace or
gRPC trace. A successful transport can still carry a rejection count.
Warnings with zero rejected items, partial rejection, total rejection and
failed calls have different evidence. This is not a live collector test or
proof of downstream persistence. The prepared entries below are unchanged.

## Saved Redis RESP2 Observations

The [offline Redis reader](redis-evidence.md) separates top-level errors,
errors inside arrays and bulk lengths in saved
[`capture-redis-resp`](live-redis-resp.md) reports. It checks measured
serial associations and counts uncorrelated replies without inferring
commands from batches. These synthetic cases add no live coverage,
general pipeline correlation, RESP3 support or access to values.

## Saved PostgreSQL Observations

The [offline PostgreSQL reader](postgres-evidence.md) links errors and
ReadyForQuery states within each socket in a saved
[`capture-postgres`](live-postgres.md) report. Only a separate ordered
exchange trace can associate Parse, Bind, Execute and Sync. Observing a
Ready in state `E` does not mean the transaction recovered. These synthetic
checks do not add live extended-query coverage.

## Saved MySQL Classic Observations

The [offline MySQL reader](mysql-evidence.md) distinguishes authentication
and command errors, NULL and empty rows, and later successful replies in a
saved [`capture-mysql`](live-mysql.md) report. Only a separate ordered client
trace can associate prepared operations, multiple results and transaction
flags. An error does not identify a rollback. This adds no live support
for binary rows, multiple results or negotiated EOF behavior.

## Saved Memcached Binary Observations

The [offline Memcached reader](memcached-evidence.md) distinguishes empty
hits, explicit misses, quiet errors and completed STAT series in a saved
[`capture-memcached`](live-memcached.md) report. Only a separate ordered
client trace shows request runs and per-connection tag associations.
The [CLI matrix](../tests/machine_error_contract_tdd/memcached_matrix.rs)
varies reply order and omissions. A segment containing multiple frames
does not prove pipelining; silence is never counted as a successful write.

## Saved MQTT 3.1.1 Observations

The [offline MQTT reader](mqtt-evidence.md) counts broker-side Session
Present, DUP, SUBACK outcomes and QoS controls per saved
[`capture-mqtt`](live-mqtt.md) report. Only a separate ordered, bidirectional
trace can follow a publication across accepted session resumptions.
It keeps the two publishers' packet ID spaces separate and does not
equate a handshake with delivery to the application.

## Saved Kafka Produce Observations

The [offline Produce reader](kafka-evidence.md) pairs requests and
responses by connection and correlation ID, then compares results by
topic index and partition. A complete result set can contain both
acknowledgements and errors. Only explicit batch references join retries,
including retries on another connection. This uses decoded synthetic
metadata; it adds no live Kafka capture or proof of transaction commit.

## Saved AMQP 0-9-1 Observations

The [offline AMQP reader](amqp-evidence.md) uses independently ordered
channel records, not the [prepared method markers](#broker-and-coordination-evidence).
It matches publisher confirms and consumer dispositions in separate tag
spaces. A returned publish can also be confirmed. Requeue requests,
redelivered flags and verified predecessor links have separate counters.
These synthetic traces do not qualify a live broker or prove delivery.

## Saved Core NATS Observations

The [offline NATS reader](nats-evidence.md) reads [capture-nats](live-nats.md)
for complete MSG/HMSG sizes and gaps. Independently ordered, redacted
traces can link publications to ordinary subscribers and queue members,
scope reused SIDs, and distinguish replies published, received, late or
ambiguous. Neither the saved sizes nor a prepared packet marker carries
those links. This adds no live request correlation or JetStream claim.

## Saved SMTP Observations

The [offline SMTP reader](smtp-evidence.md) checks [capture-smtp](live-smtp.md)
DATA turns without inventing envelope fields. Only an independent ordered
trace links RCPT slots, DATA readiness, post-dot results and subsequent
transactions on one connection. Synthetic pipeline and reset tests do
not qualify live PIPELINING, delivery, retry identity or mailbox state.

## UDP Message Evidence

The [offline cases](../tests/protocol_runtime_cases/udp_message_protocol_runtime_ir_tdd.rs) feed
synthetic headers through the packaged entries, runtime and JSON replay.
These are not new live observers. A route or a matching reply prefix
alone does not qualify an exchange.

| Family | What qualifies | Limit |
| --- | --- | --- |
| [CoAP](book/reference-coap-surface.md) | Confirmable GET, POST, PUT or DELETE with a matching piggybacked acknowledgment. Compare Message ID, exact token and response code. | No separate responses or proof that resource state changed. |
| [SSDP](book/reference-ssdp-surface.md) | Multicast-form M-SEARCH followed by a compatible search response, or a separate outbound alive/byebye NOTIFY. | A complete identifying header block is required. A 128-byte prefix may be insufficient. No device verification. |
| [TFTP](book/reference-tftp-surface.md) | Read request followed by DATA 1 or ERROR; write request followed by ACK 0. A server-selected reply port is allowed. | No file completion, server identity or option negotiation. |

Pairs require one client socket in the retained window. A mismatched
packet can still appear as a stage. These facts do not bind the peer IP.
See [message framing and bounds](dsl-reference.md#udp-message-observations).

## Security and Proxy Evidence

The [native and UDP tests](../tests/protocol_runtime_cases/secure_tunnel_protocol_runtime_ir_tdd.rs)
and [proxy tests](../tests/protocol_runtime_cases/socks5_frame_protocol_runtime_ir_tdd.rs)
use prepared packet headers. None of these ten entries qualifies from a
process, route or socket transition alone. They are not live decoders.

| Family | Evidence needed | Boundary |
| --- | --- | --- |
| [IPsec](book/reference-ipsec-security-surface.md) | A portless ESP or AH fixed header with an in-scope SPI, enough room for the trailer or declared header and the expected alignment. | No NAT traversal, security association, integrity or replay verdict. |
| [WireGuard](book/reference-wireguard-surface.md) | An outbound initiation and matching inbound response or Cookie Reply on one socket. Transport instead requires a type 4 header and compatible size in either direction. | An index match is not an authenticated handshake. Empty keepalives count as transport, not proof of application traffic. |
| [SOCKS5](book/reference-socks5-surface.md) | One ordered client conversation: offer, selected method, optional password-method envelope/status, CONNECT request and success or refusal. Authentication rejection ends before CONNECT. | A reply alone cannot identify the method. No credential validation, address extraction, TCP reassembly or confirmation of relayed traffic. |

See the [IPsec and WireGuard](dsl-reference.md#tunnel-packet-observations)
and [SOCKS5](dsl-reference.md#socks5-frame-observations) sampling contracts.

## Tunnel Session Evidence

These five entries use [prepared packet facts](../tests/protocol_runtime_cases/tunnel_session_protocol_runtime_ir_tdd.rs).
A process, route or TCP state alone cannot qualify. The entries do not
create tunnels or decode live traffic.

| Family | What qualifies | What does not follow |
| --- | --- | --- |
| [GTP-U](book/reference-gtpu-liveness-surface.md) | An outbound Echo Request and a later inbound Echo Response with Recovery, matching sequence and local port on one socket. | No unique peer identity, retry timing or proof of user-plane delivery. |
| [L2TP](book/reference-l2tp-tunnel-surface.md) | UDP/1701, version 2. A control message needs a leading Message Type AVP; a data header needs a PPP protocol field at the computed offset. | A zero-length body acknowledgment is not a control message here. No AVP value decoding or session status. |
| [PPTP](book/reference-pptp-tunnel-surface.md) | A leading TCP/1723 control header with matching type, length and cookie, or Enhanced GREv1 data with a PPP protocol field. | Ordinary GRE and ACK-only frames do not qualify. No TCP reassembly or control/data correlation. |

A mismatched Echo Response is still an observation, not a completed
exchange. L2TP and PPTP need only one qualifying direction per entry.
See [sample ranges and formats](dsl-reference.md#tunnel-packet-observations).

## Tunnel Header Evidence

These six entries use [prepared packet facts](../tests/protocol_runtime_cases/tunnel_packet_protocol_runtime_ir_tdd.rs).
A single complete header in either direction can qualify. A selected package,
a route, an IP protocol number or a UDP port alone cannot.

| Family | What qualifies | What does not follow |
| --- | --- | --- |
| [GRE](book/reference-gre-surface.md) | GREv0 with a supported inner header. Keepalive candidates require an empty protocol-type-zero message, bare or in the supported GRE/IPv4 wrapper. | A zero flags word alone is not a keepalive. No matching exchange or health check. |
| [VXLAN](book/reference-vxlan-surface.md) | UDP destination 4789, classic header with I set, full VNI and an inner Ethernet II header. Both entries require the same structure. | No tenant identity, VNI ownership or forwarding result. |
| [Geneve](book/reference-geneve-surface.md) | UDP destination 6081, version-zero data, consistent option boundaries and a supported inner header. The options entry requires a nonempty list. | No option interpretation, policy decision or endpoint acceptance. |

The UDP destination is local on ingress and remote on egress. A 128-byte
prefix cannot cover every Geneve option list. If the inner header is missing,
neither Geneve entry qualifies. See the [sampling contract](dsl-reference.md#tunnel-packet-observations).
These are not live tunnel observers.

## Routing Message Evidence

The [offline cases](../tests/protocol_runtime_cases/routing_packet_protocol_runtime_ir_tdd.rs)
exercise seven packaged entries and their standalone templates. One complete
message is evidence of that message, not of a working routing relationship.
A process, route or TCP state alone does not qualify.

| Entry | Positive observation | What it cannot tell you |
| --- | --- | --- |
| [BGP](book/reference-bgp-session-surface.md) open / keepalive | A leading BGP-4 OPEN or 19-byte KEEPALIVE in either direction on remote TCP/179. | Negotiated capabilities, established BGP state, liveness or advertised routes. |
| [OSPF](book/reference-ospf-surface.md) hello / dbdesc | An OSPFv2 Hello with whole neighbor IDs or Database Description with whole LSA headers, in either direction. | Two-way adjacency, database equality or completed synchronization. |
| [RIP](book/reference-rip-surface.md) request / response / unreachable | An outbound RIPv2 request or inbound response on remote UDP/520. Any response route with metric 16 also qualifies for the unreachable entry. | A request for the whole table also contains 16. Neither a request nor an announcement proves a local routing table change. |

The [routing predicate](dsl-reference.md#routing-packet-observations) needs
complete, consistent samples. The 25-entry RIP case supplies 504 bytes directly
as a fixture. A 128-byte prefix of that update is insufficient, even if an
early entry appears unreachable. These are not live capture commands.

## Link And ICMP Evidence

These eight entries use [prepared packet facts](../tests/protocol_runtime_cases/link_control_protocol_runtime_ir_tdd.rs),
not a live link-layer capture command. Selecting an entry, binding a process
or observing a route cannot produce protocol IR by itself.

| Entry | Evidence needed | Not established |
| --- | --- | --- |
| [ARP](book/reference-arp-surface.md) request / reply | Outbound who-has or inbound is-at with a complete Ethernet/IPv4 ARP body. | That the two messages are related, an address is owned or a cache changed. |
| [ICMP](book/reference-icmp-surface.md) / [ICMPv6](book/reference-icmpv6-surface.md) echo | Ordered request and reply on one flow with the same session, namespace, nonzero socket cookie, identifier and sequence. | Peer identity, echoed payload equality or application availability. |
| ICMP / ICMPv6 unreachable | Inbound error with a recognized code and a quote of the corresponding IP family. | Which application failed, or whether an absent reply means failure. |
| [NDP](book/reference-ndp-surface.md) solicit / advertise | Outbound NS or inbound NA with a complete eligible target. | Hop limit, options, duplicate address detection or neighbor cache state. |

An unmatched Echo reply remains a stage, not an exchange. A later reply can
match a different outstanding request. The [predicate contract](dsl-reference.md#control-packet-observations)
lists the sampling bounds and the limit on outstanding keys.

## RPC And Stream Evidence

For saved export receipts rather than these prepared packet checks, see
[Saved OTLP Observations](#saved-otlp-observations).

The [12 offline entry checks](../tests/protocol_runtime_cases/rpc_protocol_runtime_ir_tdd.rs)
separate packet stages from exchanges. For example, gRPC DATA on stream 3
can still appear in `program_flows` when the request used stream 1. It cannot
complete that call in `protocol_ir`. The same applies to HTTP/3 headers.

| Package | Evidence needed | Counterexample |
| --- | --- | --- |
| [OTLP](book/reference-otlp-surface.md) | POST to a signal path. A response entry also needs an HTTP error or a positive JSON rejection count for that signal. | A successful reply followed by an unrelated 503, a zero-count warning, or rejected metrics after a trace request. |
| [gRPC](book/reference-grpc-surface.md) | HTTP/2 request headers, then framed messages or a terminal status on that same stream. | A DATA type byte, END_STREAM flags, mismatched stream ID or truncated message. |
| [HTTP/3](book/reference-http3-surface.md) | Already-decoded QUIC STREAM payload with an HTTP/3 HEADERS block and supported static QPACK fields. | A bare STREAM tag, ciphertext, response on another stream or a close in place of a response. |

Try `--protocol http3 --entry server --json` with the built-in demo. Its
prepared request and response produce `http3_server_response` under `server`.
This is not evidence that a live UDP collector decrypted a session. Raw
packet samples can contain private values even when the IR does not.

## Operations On Shared Endpoints

These [18 entries](../tests/protocol_runtime_cases/observability_api_runtime_ir_tdd.rs)
use prepared packet facts, not live peers. Outbound HTTP/1 requests need an
aligned request line including CRLF in the first 128 bytes. Where present,
`receive_http_prefix` means only an inbound `HTTP/` prefix. It does not
pair the response with a request or prove that the operation succeeded.

| Package | What distinguishes the request | What is insufficient |
| --- | --- | --- |
| [GraphQL](book/reference-graphql-surface.md) | A simple operation in a GET query parameter or a complete JSON POST to `/graphql` within 256 bytes. | A bare POST, an ambiguous document, a 101 response or a WebSocket text frame. |
| [Prometheus](book/reference-prometheus-surface.md) | Metrics scrape, write, query, rules and alert routes. GET on `/api/v1/alerts` is a read, not alert submission. | A request cannot show evaluation or delivery. Other software can also serve `/metrics`. |
| [Loki](book/reference-loki-surface.md) | Push, query, label, series, tail and ruler paths. Rule writes require a namespace. | A tail request does not establish stream continuity or a delivered log line. |
| [Jaeger](book/reference-jaeger-surface.md) | GET versus POST on `/api/traces`, dependency and sampling routes, or an outbound compact Thrift `emitBatch` prefix on UDP 6831. | A generic UDP datagram or a collector request does not establish ingest. |

The classification fields do not copy actual queries, operation names or
trace IDs. **Raw packet facts can contain sampled request bytes.** Do not
treat a full fixture export as redacted.

## HTTP API Request Evidence

The [offline matrix](../tests/protocol_runtime_cases/search_control_protocol_runtime_ir_tdd.rs)
checks all 14 entries against other requests on the same port. Each requires
an aligned outbound HTTP/1.0 or HTTP/1.1 request line, including CRLF, in
the first 128 bytes of one packet. The [predicate](dsl-reference.md) matches
the method and path, not the query string or body.

| Package | Request evidence | What it cannot establish |
| --- | --- | --- |
| [etcd](book/reference-etcd-surface.md) | TCP 2379: health or status, Range, Put, Watch, selected lease endpoints. | Native gRPC, encrypted operations, delivered watch events or lease renewal. |
| [Consul](book/reference-consul-surface.md) | TCP 8500 or 80: selected health, catalog, service, KV and session endpoints. | Health results, stored values or lock ownership. |
| [Elasticsearch](book/reference-elasticsearch-surface.md) | TCP 9200 or 80: health, search, indexing and bulk endpoints. | Query results, document persistence or per-item status. |

With route-only demo input, `--protocol etcd --entry watch --json` shows
`resolve_member` but no `protocol_ir`. A matching request line qualifies even
if a later response is a 503. Where present, `receive_http_prefix` means
only an inbound `HTTP/` prefix, not a paired response. These fixtures do
not identify the peer software or demonstrate a live capture path.

## Broker And Coordination Evidence

The [offline checks](../tests/protocol_runtime_cases/broker_coordination_protocol_runtime_ir_tdd.rs)
cover 14 entries across three families. They compare the registered packages
with their standalone DSL files. The examples use aligned packet prefixes,
not live connections or reassembled TCP streams.

| Package | Evidence required for `protocol_ir` | Counterexample |
| --- | --- | --- |
| [Kafka](book/reference-kafka-surface.md) | Both outbound API key bytes at offsets 4 and 5 match the selected request on TCP 9092. | Inbound data does not identify the API. Matching only the low byte is not enough. |
| [AMQP](book/reference-amqp-surface.md) | Method frames on TCP 5672 match the class, method and direction in order. A denial requires a 403 close after startup. | ACK before publish, delivery without consume, or a normal close cannot complete those paths. |
| [ZooKeeper](book/reference-zookeeper-surface.md) | On TCP 2181, ordered connect prefixes, selected request opcodes, watch notification markers or explicit denial codes, depending on the entry. | An ordinary reply cannot establish a read, write, watch notification or denial. |

For example, a publish without an ACK remains visible as `send_publish`
in `program_flows`. An ACK seen earlier does not count. A later ACK can
qualify the ordered pair, but the order alone cannot identify the message.
Kafka and ZooKeeper now use `receive_broker_data` and `receive_ensemble_data`
for uncorrelated inbound data rather than naming a specific reply.
For Kafka partition outcomes, see the separate
[saved Produce trace](#saved-kafka-produce-observations).

## Database Packet Evidence

Selecting an entry asks a question. It does not establish that the packet
arrived. For example, run the CLI with its built-in demo facts:

```bash
cargo run --locked -q -- --protocol cassandra --entry result --json
```

`program_flows` shows the selected operation and the `resolve_cluster`
stage. With no matching reply, `protocol_ir` is empty. An ERROR opcode
would not qualify RESULT either. These are independent packet signals,
not request/reply matches or a live database capture.

| Package | What qualifies the selected entry | What the signal cannot tell you |
| --- | --- | --- |
| [Cassandra](book/reference-cassandra-surface.md) | On remote TCP port 9042, byte 4 matches outbound STARTUP or QUERY, or inbound AUTHENTICATE, RESULT or ERROR. | Whether a whole frame arrived or which query it belongs to. |
| [MongoDB](book/reference-mongodb-surface.md) | On 27017, bytes 12–15 match outbound OP_MSG or OP_QUERY, or inbound OP_MSG or OP_REPLY. QueryFailure also checks bit `0x02` at byte 16 of OP_REPLY. | What the BSON document says or whether the command succeeded. |
| [SQL Server](book/reference-mssql-surface.md) | On 1433, byte 0 identifies the request type or a tabular response. Token entries also check byte 8, including both row variants and all three DONE variants. | Later tokens and DONE status bits. A DONE marker alone does not establish success. |

The [package tests](../tests/protocol_runtime_cases/document_store_protocol_runtime_ir_tdd.rs)
exercise all 18 entries with prepared TCP facts. They check that missing
bytes, reversed direction, a different port and connection context alone
do not produce the selected IR, including after a JSON round trip.

## Work To 2.10.0

| Window | Deliverable | Acceptance |
| --- | --- | --- |
| 2.7.9 | Audit the first pending group against existing fixtures, starting with common infrastructure protocols. | Record the route actually exercised, or explicitly record that only package evidence was found. No promotion by name or port number. |
| From 2.8.0 | Expand operator-visible breadth. Core NATS now has a scoped CLI flow. DNS now separates a truncated UDP reply from an observed TCP query/response, with TC-only and direct-TCP controls. | For a promoted route, compare one real Linux peer with the formal CLI, include a negative control, state what is observable, and keep message contents out of new semantic reports. A DNS truncation flag alone does not prove TCP fallback. |
| From 2.9.0 | Close gaps in existing rows: version, transport, direction, failure and privacy boundaries. Review encrypted protocols explicitly as metadata-only where appropriate. | Pin reproducible Linux evidence for added claims. Verify unsupported, partial and absent data do not look like success. |
| 2.10.0 review | All 70 families classified across 363 registry entries. No families await classification. | Nine scoped TCP families and seven product UDP families overlap at DNS. Four other families have validation-peer evidence. Fixture checks and offline readers are not live decoder counts. |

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
