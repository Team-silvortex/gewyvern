# Reference: ICMPv6 Failure Surface

ICMPv6 failure models destination-unreachable style path rejection for IPv6
traffic.

## Canonical Entry

- family: `icmpv6`
- entry: `unreachable`
- shelf key: `failure`
- DSL: [dsl/icmpv6_unreachable_path.gewy](dsl/icmpv6_unreachable_path.gewy)

## Aliases

- `admin-prohibited`
- `dest-unreachable`
- `destination-unreachable`
- `icmpv6-unreachable`
- `icmpv6_unreachable`
- `no-route`
- `port-unreachable`

## Runtime Shape

- Inbound ICMPv6 type `1`, code 0 through 9 and a quoted IPv6 base header
  are required. This is a signal, not attribution to an application.
- primary failure mode: `network_unreachable`
- failure basis: `remote_or_path_rejected`

See the [offline evidence limits](../protocol-capability-map.md#link-and-icmp-evidence).

## Related Pages

- [docs/book/reference-icmpv6-surface.md](docs/book/reference-icmpv6-surface.md)
- [docs/book/reference-icmpv6-echo-surface.md](docs/book/reference-icmpv6-echo-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `admin-prohibited`
- `dest-unreachable`
- `destination-unreachable`
- `icmpv6-unreachable`
- `icmpv6_unreachable`
- `no-route`
- `port-unreachable`

<!-- gewyvern:entry-aliases:end -->
