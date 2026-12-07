# Reference: LLMNR Surface

Read this page when a host falls back to local-link name resolution instead of
ordinary DNS.

Use it for:

- `llmnr` family lookup
- default entry selection for `query`
- UDP LLMNR datagrams on port 5355
- query frames with DNS-style QR bit cleared
- response frames with DNS-style QR bit set
- protocol aliases such as `llmnr-query`, `llmnr_query`,
  `llmnr-response`, `llmnr_response`, `llmnr-error`, and `llmnr_error`
- entry aliases such as `lookup`, `local-name-query`, `answer`,
  `local-name-answer`, `nxdomain`, `servfail`, `formerr`,
  `resolution-failed`, and `local-name-failed`

Current canonical entries:

- `query` as the default entry
- `response`
- `error`

Default entry: `query`

Operator notes:

- The [fixture IR tests](../../tests/protocol_runtime_cases/llmnr_protocol_runtime_ir_tdd.rs)
  exercise client-side UDP with remote port 5355. Outbound QR=0 qualifies
  `query`; inbound QR=1 qualifies `response` even when the response is an error.
  The separate `error` entry requires QR=1 and low-nibble RCODE 1 (FORMERR),
  2 (SERVFAIL), or 3 (NXDOMAIN). Other codes or an unobserved RCODE do not
  qualify that entry.
- These are individual header observations, not matched transactions. They
  do not prove DNS fallback, successful resolution or real-peer capture.
- Payload name parsing is intentionally deferred until the IR can represent
  queried names without mixing them into generic packet predicates.

Read in this order:

1. [Protocol surface](reference-protocol-surface.md)
2. [Protocol capability map](../protocol-capability-map.md)
3. [IR lowering](reference-ir-lowering.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

<!-- gewyvern:entry-aliases:end -->
