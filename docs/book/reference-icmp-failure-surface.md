# Reference: ICMP Failure Surface

Read this page when the selected ICMP entry is `unreachable`.

This surface is for returned path-failure diagnostics:

- inbound ICMP unreachable, type `3`
- destination, host, network, or port unreachable style failures

Canonical entry:

- `unreachable`

Entry aliases:

- `dest-unreachable`
- `destination-unreachable`
- `port-unreachable`
- `host-unreachable`
- `net-unreachable`

Package aliases:

- `icmp-unreachable`
- `icmp_unreachable`

Operator interpretation:

- `receive_unreachable` needs inbound type 3, code 0 through 15, and a
  quoted IPv4 header including any options plus eight bytes of data.
- The code does not select a separate entry. A quote does not attribute the
  error to a specific application or prove that the peer generated it.

See the [offline evidence limits](../protocol-capability-map.md#link-and-icmp-evidence).

Read this alongside:

- [docs/book/reference-icmp-surface.md](docs/book/reference-icmp-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `dest-unreachable`
- `destination-unreachable`
- `host-unreachable`
- `icmp-unreachable`
- `icmp_unreachable`
- `net-unreachable`
- `port-unreachable`

<!-- gewyvern:entry-aliases:end -->
