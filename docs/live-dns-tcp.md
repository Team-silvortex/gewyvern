# Did The DNS Client Retry Over TCP?

The UDP truncation flag is a reason for a client to retry, not proof that it
did. Plain TCP is also a valid first choice ([RFC 7766, section 5](https://www.rfc-editor.org/rfc/rfc7766#section-5)).
Gewyvern reports the two observations separately.

1. On Linux, select a dedicated non-root client cgroup with the resolver in
   its own child cgroup. Start both observers **before** the client's sockets
   open. The scope lock is exclusive: use the parent for UDP, the child for
   TCP, not the same directory twice. Other workloads in the parent would
   contaminate the UDP comparison.
2. Run [the live UDP CLI](live-udp-capture.md) with `--protocol dns --entry udp`,
   the parent cgroup and `--capture-udp-port 53`. The DNS reason narrative
   points to the inbound packet fact with both QR and TC set and byte 11
   present. This is a header observation, not a resolution failure. The
   ordinary UDP export **does contain bounded packet bytes**; keep it private.
3. In another terminal run the command below against the client child. Wait
   for UDP status `running` and TCP stderr `capture-dns-tcp: ready`, then
   issue the query. The report separates `queries.frames` and
   `responses.frames` per TCP socket. Each frame contains only message ID,
   DNS message length (excluding the TCP length prefix), numeric question type
   and class, TC and the low four RCODE bits. No names or record values are
   exported by the TCP observer.

```sh
sudo gewyvern capture-dns-tcp --capture-cgroup /sys/fs/cgroup/my-resolver/client \
  --capture-tcp-port 53 --capture-seconds 15 --json
```

| Controlled client action | UDP CLI | TCP CLI | What the combination demonstrates |
| --- | --- | --- | --- |
| Default `dig`, oversized answer, EDNS off | Query and TC reply | Query and full-length response | The independent client confirmed a retry and the complete answer. |
| Same lookup with `+ignore` | Query and TC reply | No socket | Truncation observed; no TCP retry observed in this scope/window. |
| Same lookup with `+tcp` | No datagrams | Query and full-length response | Direct TCP is observable without a preceding UDP lookup. |

An identical ID or nearby timestamps on different transports do not establish
causality. On busy workloads, use a client trace to attribute a retry. An
empty TCP list is not negative evidence if capture was incomplete, late or
in the wrong scope.

## Reading A Reused Connection

Read each direction in its own wire order. With two outstanding queries, the
first response need not belong to the first query. The CLI reports IDs rather
than pairing frames by list index.

| What the test client received on one connection | What the CLI reported |
| --- | --- |
| Two complete replies: NXDOMAIN (128 bytes) first, TXT (714 bytes) second, opposite to the request order. | Both queries in send order; both replies in receive order, with their respective IDs, sizes and header RCODEs. Exit 0. |
| Complete NXDOMAIN, then only one byte of the TXT frame's two-byte length prefix. | Both queries remain `framed`; `responses.outcome=partial_frame`, `responses.frames=[]`. Exit 3. |
| Complete NXDOMAIN, then the TXT frame missing only its final byte. | Same incomplete response direction and exit 3. Having seen the full DNS header is not enough. |

**An empty frame list on a partial direction does not mean no frames arrived.**
The observer withholds that direction's entire list, including earlier complete
frames. The independent client did receive the first complete reply in both
cutoff tests. The [Linux reuse evidence](fixtures/gewyvern_dns_reuse_linux_x86_64_20261207.json)
includes direct CoreDNS pipelining as a control. A test-only relay reordered
real CoreDNS answers and controlled EOF for the other three cases; this does
not claim the server naturally reordered these queries.

## What Was Requested?

Read `question_type` and `question_class` from each frame. Even on the response
side these describe the [question section](https://www.rfc-editor.org/rfc/rfc1035#section-4.1.2),
not the answer records. For example, `question_type: 28`, `question_class: 1`,
`header_rcode: 0` means an Internet-class AAAA question and no header error.
It does **not** tell you whether the server returned an IPv6 address, or
whether IPv6 carried the query.

In the [Linux question-type test](fixtures/gewyvern_dns_question_linux_x86_64_20261207.json),
CoreDNS received A and AAAA queries for the same name on one IPv4 TCP socket.
The independent client verified an IPv4 address in the A answer and zero
answer records for AAAA. The CLI reported question types 1 and 28 with RCODE
0 for both; it did not export the address or either answer count. A separate
controlled peer split both 16-bit fields across writes and cut off the final
class byte in another run. Only complete frames contributed metadata.

**Boundaries.** New plaintext IPv4 loopback sockets; standard opcode, one
uncompressed question, up to 24 length-delimited frames per direction and 64
sockets. A frame is emitted only after its declared length is consumed. The
observer bounds the question name and skips the record sections; `framed`
does not validate the answer, prove that a client accepted it, or decode
extended RCODEs. Unsupported or partial framing marks the report incomplete
(exit 3); inspect each direction independently. No DoT, DoH, IPv6 TCP or
automatic cross-socket transaction correlation.

The [Linux evidence](fixtures/gewyvern_dns_fallback_linux_x86_64_20261207.json)
records three trials against CoreDNS 1.15.0 using independent BIND dig 9.20.24.
To repeat just this suite, follow the [TCP campaign prerequisites](field-validation.md#repeat-the-tcp-peers)
with `GEWY_DNS_FALLBACK_OUT` set to a fresh absolute directory and run
`--ignored --exact dns_fallback::production_cli_dns_fallback`.
