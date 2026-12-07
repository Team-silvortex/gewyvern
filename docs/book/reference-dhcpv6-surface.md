# Reference: DHCPv6 Surface

Read this page when an IPv6 host is negotiating, renewing, or releasing lease
state with DHCPv6 infrastructure.

Use it for:

- `dhcpv6` family lookup
- default entry selection for `solicit`
- DHCPv6 client datagrams from UDP port 546 to server port 547
- server replies from UDP port 547 back to client port 546
- protocol aliases such as `dhcpv6-solicit`, `dhcpv6_solicit`,
  `dhcp6-solicit`, `dhcp6_solicit`, `dhcpv6-request`, `dhcpv6_request`,
  `dhcp6-request`, `dhcp6_request`, `dhcpv6-release`, `dhcpv6_release`,
  `dhcp6-release`, `dhcp6_release`, `dhcpv6-renew`, `dhcpv6_renew`,
  `dhcp6-renew`, `dhcp6_renew`, `dhcpv6-rebind`, `dhcpv6_rebind`,
  `dhcp6-rebind`, and `dhcp6_rebind`
- entry aliases such as `advertise-probe`, `lease-solicit`, `reply`,
  `lease-request`, `lease-renew`, `lease-rebind`, `lease-release`, and `release-lease`

Current canonical entries:

- `solicit` as the default entry
- `request`
- `renew`
- `rebind`
- `release`

Default entry: `solicit`

Operator notes:

- The stable subset keys on DHCPv6 message type byte 0: Solicit `1`,
  Advertise `2`, Request `3`, Renew `5`, Rebind `6`, Reply `7`, and Release `8`.
- A Reply is a packet observation, not necessarily a response to an address
  Request. The `request` entry emits request-path IR only when the same flow
  has a `send_request` followed by `receive_reply` with the same captured
  24-bit transaction ID, session, network namespace and client socket.
  A different observed client operation using that ID before the reply makes
  the match ambiguous; repeated Requests with the same ID are allowed.
  The matcher tracks up to 64 distinct transaction keys per observed flow,
  and does not guess when header evidence is insufficient. Raw stages remain
  visible regardless of the match. This is not verification of client/server
  identifiers, lease options, status or address assignment.
- `--entry renew` now selects Renew, not Request. Use `--entry request`
  to retain the former address-acquisition behavior. Renew requires a
  `send_renew` followed by a matching `receive_reply` under the same
  transaction rules as Request. Either an accepted or a declined renewal
  can produce this exchange; the IR does not claim the lease was extended.
- Use `--protocol dhcpv6 --entry rebind` for a client seeking to extend a
  binding without selecting a server. A type-6 `send_rebind` must be
  followed by a matching `receive_reply`, using the same bounded XID rules
  as Renew. The CLI does not validate the Server Identifier option, decode
  the server's decision, or prove another server took over the lease.
- The `release` entry records a `send_release` stage for each observed
  outbound Release, including retries. It reports the attempt, not a
  successful lease removal; an inbound Reply alone is not a release attempt.
- It intentionally keeps DHCPv4 and DHCPv6 as separate families so lease
  state, port posture, and IPv6 neighbor context can be debugged without
  overloading the older DHCP surface.
- Confirm is not yet a supported entry.

## Live Linux Check

Use the [direct UDP collector](../live-udp-capture.md) on the **client's**
cgroup and port 547. Select `--protocol dhcpv6 --entry solicit` for
SOLICIT/ADVERTISE or `--entry request` for REQUEST/REPLY. Start capture
before opening the client socket. Raw UDP exports may contain client and
server identifiers and offered addresses; do not share them as redacted reports.

The [three Linux trials](../fixtures/gewyvern_product_dhcpv6_linux_x86_64_20261207.json)
used a real dnsmasq in an isolated server namespace. The independent client
matched transaction IDs and checked the offered address and its lifetimes;
it never configured that address. Information-request followed by Reply
produced only a `receive_reply` stage. A subsequent address exchange on the
same socket produced request-path IR without losing the second reply.

The [transaction-matching trials](../fixtures/gewyvern_product_dhcpv6_xid_linux_x86_64_20261207.json)
also sent a Request selecting an absent server, then an Information-request
on the same socket. The real configuration Reply did not satisfy the pending
Request. A later Request selecting the actual server matched its own Reply.

The [Release trials](../fixtures/gewyvern_product_dhcpv6_release_linux_x86_64_20261207.json)
ran the same collector with `--entry release`. A Request/Reply without
a Release produced no release IR. A Release selecting an absent server
produced one send stage and left the binding intact. A Release to the
actual server removed the binding; a second Release with a new transaction
ID produced a second send stage. Its Reply had top-level Success but
IA-level NoBinding. The independent client checked those statuses and
the private dnsmasq lease file; the CLI does not decode or assert them.
The distinction between message and IA status is specified in
[RFC 9915, section 18.3.7](https://www.rfc-editor.org/rfc/rfc9915.html#section-18.3.7).

In the [Renew trials](../fixtures/gewyvern_product_dhcpv6_renew_linux_x86_64_20261207.json),
`--protocol dhcpv6 --entry renew` matched a Renew/Reply both when the
private dnsmasq binding's expiry advanced and when an already released IA
received NoBinding without being recreated. An ordinary Request/Reply and
an Information-request Reply after an unanswered Renew produced no renew IR.
The client, not the CLI, checked lease expiry, address and IA status. Other
servers can apply a different missing-binding policy; see
[RFC 9915, section 18.3.4](https://www.rfc-editor.org/rfc/rfc9915.html#section-18.3.4).

In the [Rebind trials](../fixtures/gewyvern_product_dhcpv6_rebind_linux_x86_64_20261207.json),
a multicast Rebind without a Server Identifier extended a binding on the
single dnsmasq peer. After Release, the same kind of Rebind got a matching
Reply with top-level NoAddrsAvail; the binding remained absent. Both matched
as exchanges. A valid Renew alone did not. A Rebind carrying a Server
Identifier was ignored by this peer; the next Information-request Reply
remained visible but did not match. Those trials used a single server.
See [RFC 9915, section 18.3.5](https://www.rfc-editor.org/rfc/rfc9915.html#section-18.3.5)
for the distinction between a Rebind exchange and the server's policy.

### Did a second server take over?

A `dhcpv6_rebind` exchange alone cannot answer this. In the
[two-server Linux trials](../fixtures/gewyvern_product_dhcpv6_handoff_linux_x86_64_20261207.json),
A granted an address and then exited. Only then did B start, with a different
server identity and a private database containing no client leases. The same
client socket sent a multicast Rebind and then a Renew selecting B.

| B's policy in this lab | Rebind Reply | Independent check on B | Formal CLI |
| --- | --- | --- | --- |
| Authoritative | Same address, positive lifetimes | B created the binding for the same client DUID, IAID and address. Its persisted expiry advanced on the directed Renew. | `dhcpv6_rebind` |
| Non-authoritative | NoAddrsAvail | B never created the binding. The directed Renew returned IA NoBinding. | `dhcpv6_rebind` |

Do not infer takeover from the raw reply count either: the Request to A and
the later Renew to B also produce `receive_reply` stages. A's stopped lease
file retained its old record in both cases. This was not lease replication,
simultaneous service or a failover between physical machines.

To repeat, build `--test production_capture_linux_tdd` on Linux. On an
authorized cgroup-v2/BPF host with iproute2, bpftool and DHCPv6-enabled
dnsmasq, set `GEWY_DHCP6_OUT` to a fresh absolute private directory path
and run the built test executable with
`--ignored --exact network::dhcpv6::production_cli_dhcpv6`.
For the two-server trial, set `GEWY_DHCP6_HANDOFF_OUT` to a new absolute
private directory and use
`--ignored --exact network::dhcpv6::handoff::production_cli_dhcpv6_handoff`.
It also requires Linux bridge and veth support. Raw captures, client socket
traces and private lease snapshots can contain peer and binding identifiers;
do not publish them as redacted evidence.

Read in this order:

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-dhcpv6-surface.md](docs/book/reference-dhcpv6-surface.md)
3. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

<!-- gewyvern:entry-aliases:end -->
