# Reference: NBNS Surface

Read this page when a host uses legacy NetBIOS Name Service traffic for
local-network name discovery.

Use it for:

- `nbns` family lookup
- default entry selection for `query`
- UDP NBNS datagrams on port 137
- query frames with DNS-style QR bit cleared
- response frames with DNS-style QR bit set
- negative responses with DNS-style rcode values for name error or refused
- protocol aliases such as `nbns-query`, `nbns_query`,
  `netbios-name-query`, `nbns-response`, `nbns_response`,
  `netbios-name-response`, `nbns-negative`, `nbns_negative`, and
  `netbios-name-negative`
- entry aliases such as `name-query`, `netbios-query`, `name-answer`,
  `netbios-answer`, `name-negative`, `name-not-found`, and
  `netbios-not-found`

Current canonical entries:

- `query` as the default entry
- `response`
- `negative`

Default entry: `query`

Operator notes:

- Treat NBNS as legacy local-name discovery. It is especially useful when a
  Windows-style service path works by host name on one segment but fails across
  routed or hardened environments.
- The [fixture IR tests](../../tests/protocol_runtime_cases/nbns_protocol_runtime_ir_tdd.rs)
  exercise client-side UDP with remote port 137. Outbound QR=0 qualifies
  `query`; inbound QR=1 qualifies `response` even for a negative answer.
  The separate `negative` entry requires QR=1 and low-nibble RCODE 3
  (name error) or 5 (refused); an absent or different code does not qualify.
  These header signals do not validate the opcode, pair a reply with a query,
  prove a successful lookup or establish real-peer capture.
- Prefer DNS, mDNS, and LLMNR surfaces when they are present; use NBNS to
  explain older fallback behavior or unexpected local broadcast chatter.
- Payload name decoding is intentionally deferred until the protocol IR can
  represent queried NetBIOS names without overloading packet predicates.

Read in this order:

1. [Protocol surface](reference-protocol-surface.md)
2. [Protocol capability map](../protocol-capability-map.md)
3. [IR lowering](reference-ir-lowering.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

<!-- gewyvern:entry-aliases:end -->
