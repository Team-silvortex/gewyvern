# Reference: OSPF Neighbor Surface

OSPF neighbor surfaces expose Hello traffic used to discover and maintain
adjacency on IP protocol 89.

## Canonical Entry

- family: `ospf`
- entry: `hello`
- shelf key: `neighbor`
- DSL: [dsl/ospf_hello_path.gewy](dsl/ospf_hello_path.gewy)

## Aliases

- `neighbor-hello`
- `ospf-hello`
- `ospf_hello`

## Runtime Shape

- Require an OSPFv2 type `1` packet with matching declared length, nonzero
  router ID, Hello interval and dead interval. The fixed portion is 44 bytes.
- Zero or more complete four-byte neighbor IDs may follow. A partial ID
  rejects the candidate. A sent or received Hello does not prove adjacency.
- See [routing evidence limits](../protocol-capability-map.md#routing-message-evidence).

## Related Pages

- [docs/book/reference-ospf-surface.md](docs/book/reference-ospf-surface.md)
- [docs/book/reference-ospf-database-surface.md](docs/book/reference-ospf-database-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `neighbor-hello`
- `ospf-hello`
- `ospf_hello`

<!-- gewyvern:entry-aliases:end -->
