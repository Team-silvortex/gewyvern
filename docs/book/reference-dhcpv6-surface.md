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
  When the capture sees overlapping Renews on the same client endpoint and
  XID but different sockets, their Replies are marked uncertain rather
  than qualifying this exchange (see the socket-reopen case below).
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

Use the [direct UDP collector](../live-udp-capture.md) on the client's cgroup
with `--capture-udp-port 547 --protocol dhcpv6 --entry renew` for Renew.
Start before the first request you want to correlate. Raw packet prefixes
can contain client identifiers and addresses; the linked reports are redacted.

### What if the socket closes and its endpoint is reused?

A socket cookie identifies **where a packet was delivered**, not which
request caused it. Read the packet facts and program stages before treating
an operation-kind IR label as evidence of an exchange.

| Evidence in the capture | Interpretation |
| --- | --- |
| Same endpoint and XID on different cookies; the first Renew is still unanswered | A matching Reply is visible as `receive_reply` with `reply_attribution_uncertain: true`. It does not qualify Renew IR; a second Reply does not settle the ambiguity. |
| Old socket received its matching Reply before a new cookie reused the endpoint and XID | The old Renew is settled. A matching Reply on the new cookie can qualify the new exchange without an uncertainty flag. |
| The replacement uses a different XID | The old Reply does not qualify the new Renew, even if delivered to the new socket. |
| Two live sockets use distinct local addresses with the same XID | The endpoint tags distinguish them; one socket's receive does not qualify the other's send. |
| The earlier send is outside the capture, or facts lack endpoint tags | There is no evidence to mark an overlap. A delayed Reply can still match; absence of the flag is not proof of causation. |

Compare `dhcpv6_endpoint` only within one collector run. An unrelated
unambiguous exchange in the window can still emit `dhcpv6_renew`; it is
not a per-transaction counter. Use a fresh XID for a new transaction under
your control, not for retransmissions of the same one.

See the [Linux qualification runbook](../live-dhcpv6-qualification.md) for
the peer lease checks, held-packet controls, before/after socket-reopen
results and exact test commands. The [capability map](../protocol-capability-map.md)
indexes the supporting reports.

Read in this order:

1. [Protocol surface](reference-protocol-surface.md)
2. [DHCPv6 Linux qualification](../live-dhcpv6-qualification.md)
3. [IR lowering](reference-ir-lowering.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

<!-- gewyvern:entry-aliases:end -->
