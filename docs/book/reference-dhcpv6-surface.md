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

### Who answered Renew after A came back?

In the [stale-server restart trials](../fixtures/gewyvern_product_dhcpv6_stale_return_linux_x86_64_20261207.json),
A restarted from its original file **after** B adopted the binding. Both were
listening and held the same client DUID, IAID and address; A's expiry was
older. Both received the multicast Renew, but the request selected only one
server by its Server Identifier.

| Selected server | Who sent the matching Reply? | Change in A's stored expiry | Change in B's stored expiry |
| --- | --- | --- | --- |
| B | B only | 0 in all three trials | +1, +2, +1 seconds |
| A (fresh control) | A only | +3, +2, +3 seconds | 0 in all three trials |

These differences are changes in absolute expiry, not lease lengths. The
client checked the reply source address, server DUID and transaction ID;
independent namespace counters and lease snapshots agreed. `--entry renew`
produced `dhcpv6_renew` in **both** cases. It confirms the exchange, not
which server updated a lease or that the other server discarded its record.

### Can one Rebind have two Replies?

Yes. In the [two-reply Linux trials](../fixtures/gewyvern_product_dhcpv6_two_replies_linux_x86_64_20261207.json),
the same client sent one multicast Rebind without a Server Identifier after
A returned with its old binding and B was still serving its adopted binding.
Both sent a Reply with the request's XID, the same IA and address, and their
own server identifiers. Both extended their private binding: A's stored
expiry advanced by 3, 2 and 3 seconds across the trials; B's by 2, 1 and 1.
This does not establish a single owner or which Reply a client should use.

The CLI capture started **after** B's earlier takeover exchange. Each final
export had one `send_rebind` and two `receive_reply` stages tied to three
distinct packet facts. Count the outbound message and correlate the XID to
see one request with two replies. Neither the reply count nor the single
`dhcpv6_rebind` operation-kind entry is a count of transactions.

### Which server renews after both replied?

In [four Linux runs](../fixtures/gewyvern_product_dhcpv6_followup_linux_x86_64_20261207.json)
the client explicitly chose A or B by Server Identifier, not by which Reply
arrived first. Both peers received the subsequent multicast Renew; only the
selected peer replied and moved its stored expiry forward (2 seconds in each
run). The unselected peer still held its binding at the same expiry.

Each CLI entry saw five packets on the original socket: Rebind and two Replies
with one XID, then Renew and one Reply with another. Both entries showed three
`receive_reply` stages. The `renew` entry only labeled the Renew send, and
the `rebind` entry only labeled the Rebind send. Use the packet XID rather
than the generic phase to associate a Reply; use peer evidence, not the CLI
operation label, to establish whose lease actually changed.

### Can a late Rebind Reply complete a Renew?

No, not with the distinct XIDs in the [three held-reply Linux trials](../fixtures/gewyvern_product_dhcpv6_held_reply_linux_x86_64_20261207.json).
The client received B's Rebind Reply and immediately selected B for Renew.
Once both peers' real responses were queued, the test released A first.
Two formal `renew` collectors observed the same socket in each trial:

| Last packet delivered | Wire XIDs in order | Packet facts | Qualified operation |
| --- | --- | ---: | --- |
| A's delayed Rebind Reply; B's Renew Reply still queued | X, X, Y, X | 4 | None |
| B's Renew Reply released | X, X, Y, X, Y | 5 | `dhcpv6_renew` |

X is the Rebind XID and Y is the Renew XID. The short observer actually
stopped before B's gate opened: `receive_reply` after `send_renew` was
visible, but not sufficient to qualify the exchange. Client-side source and
server-DUID checks distinguish A and B independently of the CLI.

### What does a Renew retransmission look like?

In [three Linux retry trials](../fixtures/gewyvern_product_dhcpv6_renew_retry_linux_x86_64_20261207.json)
the client sent Renew twice on the same socket with the same XID, server DUID
and binding, updating only Elapsed Time. B generated two genuine replies.
Even with A's old Rebind Reply already delivered, the formal `renew` entry
retained both send attempts without qualifying Renew until B's first reply:

| Matching Renew replies delivered | Packet facts (including Rebind) | Renew send stages | Qualified operation |
| ---: | ---: | ---: | --- |
| 0 (both held) | 5 | 2 | None |
| 1 (the second still held) | 6 | 2 | `dhcpv6_renew` |
| 2 | 7 | 2 | `dhcpv6_renew` |

The final Reply has its own fact and stage. The two sends are attempts by
one client transaction in this test; the operation label does not count
transactions or identify which send prompted a particular Reply.

### Can an old Renew Reply complete the next Renew?

Not when the XIDs differ. In [three Linux runs](../fixtures/gewyvern_product_dhcpv6_next_renew_linux_x86_64_20261207.json),
the client sent Renew Y twice and, on receiving B's first Reply Y, immediately
sent Renew Z to B on the same socket. B's second Reply Y was released while
Reply Z was still queued. Two observers saw the same traffic starting after
both sends of Y, so a match for Y could not mask a false positive for Z:

| Focused capture in arrival order | Renew IR |
| --- | --- |
| Reply Y, send Z, delayed Reply Y | None |
| Reply Y, send Z, delayed Reply Y, Reply Z | `dhcpv6_renew` |

The full capture retained three Renew sends (Y, Y, Z) and three Renew replies
(Y, Y, Z), but only **one operation-kind label**. To reconstruct the two
transactions, correlate XIDs on the socket's packet facts; the IR is not a
per-XID list of completed transactions.

In the [reverse-order trials](../fixtures/gewyvern_product_dhcpv6_new_first_linux_x86_64_20261207.json),
B's new Reply Z was released while its old retry Reply Y was still queued.
The focused observer saw `Reply Y, send Z, Reply Z` and already qualified
Renew. Releasing Y added exactly one old-XID packet and one `receive_reply`
stage, with no new send or change to the exported IR. An observer started
after Z completed saw only the late Reply Y and qualified no operation.
The CLI preserves the evidence to distinguish the replies, but does not
attach a transaction-completed counter to either one.

### Is matching the XID and ports enough?

No. In the [two-socket Linux trials](../fixtures/gewyvern_product_dhcpv6_two_sockets_linux_x86_64_20261207.json)
two simultaneously open sockets in the same client network namespace sent
byte-identical Renew requests to B, with the same XID, DUID, IA and UDP
ports. Each bound a different local link-local address on port 546.
The focused captures began with the first socket's Reply already queued.

| Focused capture, in arrival order | Transport flows | Renew IR |
| --- | ---: | --- |
| New socket sends; old socket receives | 2 | None |
| New socket sends; old socket receives; new socket receives | 2 | `dhcpv6_renew` |

The socket cookies in the packet facts distinguish the two exchanges. One
operation-kind label in the full capture still does not count them. This
live-socket result does not extend to a socket closed and rebound.

### What if the socket closes and its endpoint is reused?

In [three paired Linux reopen trials](../fixtures/gewyvern_product_dhcpv6_socket_reopen_linux_x86_64_20261207.json),
B's original Reply was held at egress while the old socket closed. UDP/546
was verified unbound before the replacement socket bound the same IPv6
address, scope and port. The old and new sends had different cookies, but
**both Replies were delivered with the new socket's cookie**.

The [Linux attribution regression](../fixtures/gewyvern_product_dhcpv6_renew_attribution_linux_x86_64_20261207.json)
starts the CLI before **both** sends, and checks it while B still holds
the second Reply, then again after delivery:

| Visible requests | Only B's old Reply released | B's new Reply also released |
| --- | --- | --- |
| Reopened endpoint, same XID | Reply attribution uncertain, no Renew IR | Both Replies uncertain, still no Renew IR |
| Same endpoint, fresh XID | Reply recorded, no Renew IR | `dhcpv6_renew` now present |
| Two live sockets, different local addresses, same XID | Reply on old socket qualifies its Renew | Reply on new socket also recorded; neither uncertain |

If the old socket **reads its matching Reply before closing**, the result
changes. In [three settled-reopen Linux trials](../fixtures/gewyvern_product_dhcpv6_settled_renew_linux_x86_64_20261207.json)
the full capture showed Renew/Reply on the old cookie, then Renew/Reply
on the new cookie, all with the same endpoint and XID. Neither Reply was
uncertain. A CLI started after close saw no Renew IR while B held the new
Reply; another covering only the new pair qualified Renew after delivery.
This distinguishes a new match from the old operation label in the full export.

The production Linux collector adds an opaque, capture-local `dhcpv6_endpoint`
to direct client packet facts; do not compare these tags between collectors.
An overlapping send is not proof that a socket closed. The stage remains
`receive_reply` with the observed delivery cookie; `reply_attribution_uncertain: true`
means this Reply cannot qualify Renew IR. An independent match elsewhere
in the window can still produce the operation-kind label.

If the earlier send is outside the capture, or the facts lack endpoint tags
(including older exports), the matcher cannot establish this overlap. In
that view a delayed Reply can still match the new send. Absence of the
uncertainty flag is not proof of causation or successful lease extension.
If the client is under your control, use a fresh XID for a new transaction
when reopening the endpoint. This concerns new transactions, not retries.

To repeat, build `--test production_capture_linux_tdd` on Linux. On an
authorized cgroup-v2/BPF host with iproute2, bpftool and DHCPv6-enabled
dnsmasq, set `GEWY_DHCP6_OUT` to a fresh absolute private directory path
and run the built test executable with
`--ignored --exact network::dhcpv6::production_cli_dhcpv6`.
For the two-server trial, set `GEWY_DHCP6_HANDOFF_OUT` to a new absolute
private directory and use
`--ignored --exact network::dhcpv6::handoff::production_cli_dhcpv6_handoff`.
To include A's restart, set `GEWY_DHCP6_RETURN_OUT` to another fresh
directory and run
`--ignored --exact network::dhcpv6::handoff::returning::production_cli_dhcpv6_stale_return`.
For the multicast two-reply case, set `GEWY_DHCP6_FANOUT_OUT` to a fresh
absolute directory and run
`--ignored --exact network::dhcpv6::handoff::fanout::production_cli_dhcpv6_two_replies`.
For the follow-up Renew matrix, set `GEWY_DHCP6_FOLLOWUP_OUT` to a new
absolute directory and run
`--ignored --exact network::dhcpv6::handoff::fanout::production_cli_dhcpv6_renew_after_two_replies`.
For the held-reply case, use another fresh directory in `GEWY_DHCP6_HELD_OUT`
and run `--ignored --exact network::dhcpv6::handoff::held::production_cli_dhcpv6_held_renew_reply`.
It requires `tc` with the prio/plug queue disciplines and flower classifier.
For staged delivery after a Renew retry, use `GEWY_DHCP6_RETRY_OUT` and
`--ignored --exact network::dhcpv6::handoff::held::production_cli_dhcpv6_retry_before_renew_reply`
with the same prerequisites.
For a fresh Renew overlapping the old retry reply, use `GEWY_DHCP6_NEXT_OUT` and
`--ignored --exact network::dhcpv6::handoff::held::production_cli_dhcpv6_next_renew_with_stale_retry`.
For new-first delivery using two independently gated queues, use a fresh
`GEWY_DHCP6_NEW_FIRST_OUT` and
`--ignored --exact network::dhcpv6::handoff::held::reverse::production_cli_dhcpv6_new_reply_before_stale_retry`.
For the same XID on two live client sockets, set `GEWY_DHCP6_SOCKETS_OUT` to
a fresh directory and use `--ignored --exact network::dhcpv6::handoff::held::sockets::production_cli_dhcpv6_same_xid_separate_sockets`.
For close/rebind on the same endpoint, set `GEWY_DHCP6_REOPEN_OUT` to a
fresh directory and use `--ignored --exact network::dhcpv6::handoff::held::sockets::production_cli_dhcpv6_same_endpoint_reopened`.
It runs both same-XID and fresh-XID cases.
For reuse after the old Reply has been read, set `GEWY_DHCP6_SETTLED_OUT`
to a fresh directory and run
`--ignored --exact network::dhcpv6::handoff::held::sockets::production_cli_dhcpv6_reopen_after_settled_renew`.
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
