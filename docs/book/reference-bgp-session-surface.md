# Reference: BGP Session Surface

The session shelf identifies BGP-4 OPEN and KEEPALIVE messages. Neither
message proves the state of the peer.

## Canonical Entries

- family: `bgp`
- entries: `open`, `keepalive`
- shelf key: `session`
- DSL: [dsl/bgp_open_path.gewy](../../dsl/bgp_open_path.gewy)
- DSL: [dsl/bgp_keepalive_path.gewy](../../dsl/bgp_keepalive_path.gewy)

## Aliases

- `bgp-open`
- `bgp_open`
- `peer-open`
- `session-open`
- `bgp-keepalive`
- `bgp_keepalive`
- `keep-alive`
- `session-keepalive`

## Runtime Shape

- Require a complete leading message on remote TCP port `179`. The first
  16 bytes must be the all-ones marker. Offset 18 alone is insufficient.
- Type `1` requires a classic OPEN of 29 to 284 bytes. The optional parameter
  length and every parameter envelope must fit. Capabilities are not decoded.
- Type `4` requires a declared length of 19 bytes. A following message does
  not invalidate a complete leading KEEPALIVE.
- Both directions qualify separately. No reassembly, session confirmation
  or liveness claim follows from these [offline observations](../protocol-capability-map.md#routing-message-evidence).

## Related Pages

- [docs/book/reference-bgp-surface.md](reference-bgp-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `bgp-keepalive`
- `bgp-open`
- `bgp_keepalive`
- `bgp_open`
- `keep-alive`
- `peer-open`
- `session-keepalive`
- `session-open`

<!-- gewyvern:entry-aliases:end -->
