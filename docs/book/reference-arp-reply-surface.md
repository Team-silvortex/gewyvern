# Reference: ARP Reply Surface

Read this page when the selected ARP entry is `reply`.

This surface is for local-link address resolution answers:

- Ethernet ARP hardware type `1`
- protocol type IPv4 `0x0800`
- ARP opcode `2`, commonly read as is-at

Canonical entry:

- `reply`

Entry aliases:

- `is-at`
- `neighbor-reply`
- `mac-resolution`

Package aliases:

- `arp-reply`
- `arp_reply`
- `is-at`

Operator interpretation:

- `receive_is_at` needs an inbound 28-byte Ethernet/IPv4 ARP body, with
  address widths 6 and 4 and opcode 2.
- An advertisement may be unsolicited. The entry does not identify a matching
  request, validate address ownership or confirm a neighbor cache update.

See the [offline evidence limits](../protocol-capability-map.md#link-and-icmp-evidence).

Read this alongside:

- [docs/book/reference-arp-surface.md](docs/book/reference-arp-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `arp-reply`
- `arp_reply`
- `is-at`
- `mac-resolution`
- `neighbor-reply`

<!-- gewyvern:entry-aliases:end -->
