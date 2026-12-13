# Reference: IPsec Security Surface

This shelf groups IPsec entries that describe secure network-layer packet
posture.

Read this alongside:

- [docs/book/reference-ipsec-surface.md](docs/book/reference-ipsec-surface.md)
- [docs/book/reference-protocol-family-shelves.md](docs/book/reference-protocol-family-shelves.md)

## Shelf

- key: `security`
- label: `Security`
- entries: `esp`, `ah`

## Entries

### `esp`

Require the eight-byte ESP header and room for a trailer. The native IP
payload length must be at least 12 and divisible by four. No encrypted
body, integrity value or inner header is needed.

The runtime phases are:

- `resolve_secure_path`
- `send_esp_packet`
- `receive_esp_packet`

### `ah`

Read the 12-byte fixed header. The declared size is (Payload Len + 2)
times four. It must fit the IP payload, leave room for an integrity value
and be a multiple of eight on IPv6.

The runtime phases are:

- `resolve_authenticated_path`
- `send_ah_packet`
- `receive_ah_packet`

## Boundary

Only portless facts with SPI above 255 are in scope. Route stages are
context, not authentication evidence. The sequence word need not be
nonzero. See the [header checks](../dsl-reference.md#tunnel-packet-observations).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `ah`
- `auth-header`
- `authenticated-header`
- `esp`
- `ipsec-ah`
- `ipsec-esp`
- `ipsec_ah`
- `ipsec_esp`
- `secure-encapsulation`

<!-- gewyvern:entry-aliases:end -->
