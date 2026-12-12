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
uses workspace changes after 2.8.2. It checks real Caddy data chunks,
trailers and the next response on the same connection, without adding a
new command or protocol family.
The [HTTP/1.1 request timing comparison](live-http-status.md#request-timing)
adds opt-in bidirectional evidence on the same route: pipelined requests,
interim responses and client-observed time to the final response. The
[method comparison](live-http-status.md#additional-http-methods) extends
GET, HEAD and POST to PUT, PATCH, DELETE and OPTIONS (path or `*`).
An early reply is not attributed to an unfinished upload.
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
