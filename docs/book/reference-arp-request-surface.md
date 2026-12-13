# Reference: ARP Request Surface

Read this page when the selected ARP entry is `request`.

This surface is for local-link address resolution probes:

- Ethernet ARP hardware type `1`
- protocol type IPv4 `0x0800`
- ARP opcode `1`, commonly read as who-has

Canonical entry:

- `request`

Entry aliases:

- `who-has`
- `resolve-ip`
- `neighbor-request`

Package aliases:

- `arp-request`
- `arp_request`
- `who-has`

Operator interpretation:

- `send_who_has` needs an outbound 28-byte Ethernet/IPv4 ARP body, with
  address widths 6 and 4 and opcode 1.
- This is a request candidate only. A missing reply does not establish
  neighbor resolution failure.

See the [offline evidence limits](../protocol-capability-map.md#link-and-icmp-evidence).

Read this alongside:

- [docs/book/reference-arp-surface.md](docs/book/reference-arp-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `arp-request`
- `arp_request`
- `neighbor-request`
- `resolve-ip`
- `who-has`

<!-- gewyvern:entry-aliases:end -->
