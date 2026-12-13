# Reference: NDP Advertisement Surface

NDP advertisement models an IPv6 Neighbor Advertisement response.

## Canonical Entry

- family: `ndp`
- entry: `advertise`
- shelf key: `advertise`
- DSL: [dsl/ndp_advertise_path.gewy](dsl/ndp_advertise_path.gewy)

## Aliases

- `advertisement`
- `na`
- `ndp-advertise`
- `ndp_advertise`
- `neighbor-advertisement`

## Runtime Shape

- Inbound ICMPv6 type `136`, code zero and a 24-byte fixed body with
  a nonzero, non-multicast target are required.
- The advertisement can be unsolicited. It does not prove ownership,
  neighbor cache state or reachability.
- category: `neighbor-resolution-path`

See the [offline evidence limits](../protocol-capability-map.md#link-and-icmp-evidence).

## Related Pages

- [docs/book/reference-ndp-surface.md](docs/book/reference-ndp-surface.md)
- [docs/book/reference-ndp-solicit-surface.md](docs/book/reference-ndp-solicit-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `advertisement`
- `na`
- `ndp-advertise`
- `ndp_advertise`
- `neighbor-advertisement`

<!-- gewyvern:entry-aliases:end -->
