# Reference: OSPF Database Surface

OSPF database surfaces expose Database Description packets exchanged while
routers form or repair adjacency.

## Canonical Entry

- family: `ospf`
- entry: `dbdesc`
- shelf key: `database`
- DSL: [dsl/ospf_dbdesc_path.gewy](dsl/ospf_dbdesc_path.gewy)

## Aliases

- `database-description`
- `db-description`
- `dd`
- `ospf-dbdesc`
- `ospf_dbdesc`

## Runtime Shape

- Require OSPFv2 type `2` with 32 fixed bytes. The initial I/M/MS packet
  carries no summaries. Later descriptions may carry 20-byte LSA headers.
- The LSA length describes the original advertisement, not the number of
  bytes to skip in this packet. A partial header does not qualify.
- Either direction can qualify. See [routing evidence limits](../protocol-capability-map.md#routing-message-evidence).

## Related Pages

- [docs/book/reference-ospf-surface.md](docs/book/reference-ospf-surface.md)
- [docs/book/reference-ospf-neighbor-surface.md](docs/book/reference-ospf-neighbor-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `database-description`
- `db-description`
- `dd`
- `ospf-dbdesc`
- `ospf_dbdesc`

<!-- gewyvern:entry-aliases:end -->
