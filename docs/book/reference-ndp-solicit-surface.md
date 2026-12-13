# Reference: NDP Solicitation Surface

NDP solicitation models an IPv6 Neighbor Solicitation message.

## Canonical Entry

- family: `ndp`
- entry: `solicit`
- shelf key: `solicit`
- DSL: [dsl/ndp_solicit_path.gewy](dsl/ndp_solicit_path.gewy)

## Aliases

- `ndp-solicit`
- `ndp_solicit`
- `neighbor-solicitation`
- `ns`
- `solicitation`

## Runtime Shape

- Outbound ICMPv6 type `135`, code zero and a 24-byte fixed body with
  a nonzero, non-multicast target are required.
- This does not establish that a neighbor responded or that duplicate
  address detection took place.
- category: `neighbor-resolution-path`

See the [offline evidence limits](../protocol-capability-map.md#link-and-icmp-evidence).

## Related Pages

- [docs/book/reference-ndp-surface.md](docs/book/reference-ndp-surface.md)
- [docs/book/reference-ndp-advertise-surface.md](docs/book/reference-ndp-advertise-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `ndp-solicit`
- `ndp_solicit`
- `neighbor-solicitation`
- `ns`
- `solicitation`

<!-- gewyvern:entry-aliases:end -->
