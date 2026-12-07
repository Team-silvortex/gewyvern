# Protocol Capability Map

**2.7.8 baseline, for review at 2.10.0.** The [registry](book/reference-protocol-surface.md)
has 70 canonical families and 361 package entries. Registry presence means a
package can be selected. It does not mean the installed CLI decodes that
protocol from live traffic.

Start with the question you want to answer:

| Question | Evidence in the 2.7.8 baseline | Boundary |
| --- | --- | --- |
| What can the CLI identify on a TCP connection? | Nine scoped commands: [HTTP/1.1](live-http-status.md), [HTTP/2](live-http2.md), [Redis RESP2](live-redis-resp.md), [PostgreSQL](live-postgres.md), [Memcached binary](live-memcached.md), [MySQL Classic](live-mysql.md), [MQTT 3.1.1](live-mqtt.md), [Core NATS](live-nats.md), [DNS/TCP](live-dns-tcp.md). | Eight families: both HTTP commands map to `http`. These are bounded plaintext Linux observations, not complete decoders or encrypted-session support. |
| For which UDP protocols were product observations compared with a real peer? | [Direct UDP capture](live-udp-capture.md): DNS over IPv4/IPv6; NTP, SNMP and STUN over IPv4. | Four families. Byte comparisons cover small datagrams (up to 128 bytes). An independent client's transaction checks are not product-side correlation. |
| Which other real peers have evidence, but no dedicated product observer indexed here? | FTP, LDAP, POP3, RTSP and SMTP. | Five families tested through validation tooling. Do not advertise the lab procedure as a shipped command. |
| What can the runtime recognize from prepared inputs? | TLS ClientHello/Alert, QUIC Retry/Close and SSH channel/authentication cases have positive and negative IR tests. | Three families indexed at fixture level. This demonstrates interpretation of the input, not live detection or decryption. |
| What about the other 51 families? | Each is listed by canonical name in `needs_audit`. | Evidence has not been classified here. This is neither proof of live support nor a claim that these families lack tests. |

The [machine-readable map](../project/status/protocol-capability-map.json)
indexes each observation, its limit, and the dated Linux result or fixture test. It is an
evidence index, not a second maturity score. A family may have multiple
routes; count distinct family names, not records, aliases or CLI switches.

## Work To 2.10.0

| Window | Deliverable | Acceptance |
| --- | --- | --- |
| 2.7.9 | Audit the first pending group against existing fixtures, starting with common infrastructure protocols. | Record the route actually exercised, or explicitly record that only package evidence was found. No promotion by name or port number. |
| 2.8.x | Expand operator-visible breadth. Core NATS now has a scoped CLI flow. DNS now separates a truncated UDP reply from an observed TCP query/response, with TC-only and direct-TCP controls. | For a promoted route, compare one real Linux peer with the formal CLI, include a negative control, state what is observable, and keep message contents out of new semantic reports. A DNS truncation flag alone does not prove TCP fallback. |
| 2.9.x | Close gaps in existing rows: version, transport, direction, failure and privacy boundaries. Review encrypted protocols explicitly as metadata-only where appropriate. | Pin reproducible Linux evidence for added claims. Verify unsupported, partial and absent data do not look like success. |
| Before 2.10.0 | Review all canonical families and publish the remaining limits. | Every family has a reviewed disposition, including package-only where justified. Every product claim links to its entry point, an observation, a limit and evidence. No requirement for 70 live decoders. |

For each patch, pick one operator question. If the route already exists, use
the patch to close a meaningful blind spot rather than adding another command.
When evidence changes, update the map and the relevant observer guide; update
the [status tensor](../project/status/catalog.json) only when its own gate changes.
The offline inventory test checks the map against the actual package registry,
the scoped TCP command inventory and the checked-in evidence files.
