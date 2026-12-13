# Reference: BGP Protocol Surface

The BGP shelf distinguishes OPEN and KEEPALIVE messages in prepared
TCP packet facts. It does not inspect UPDATE messages.

## Registry Lookup

- `bgp` family lookup
- Default entry: `open`
- package aliases: `bgp-keepalive`, `bgp-open`, `bgp_keepalive`,
  `bgp_open`, `keep-alive`, `peer-open`, `session-keepalive`,
  `session-open`

## Entries

- [docs/book/reference-bgp-session-surface.md](docs/book/reference-bgp-session-surface.md)

## Operator Model

A single message in either direction is enough to identify its type. A TCP
connection to port 179 alone is not. See the [routing evidence limits](../protocol-capability-map.md#routing-message-evidence).

## Book Path

Read this after:

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)

Then continue with:

1. [docs/book/reference-bgp-session-surface.md](docs/book/reference-bgp-session-surface.md)
2. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
