# Reference: WireGuard Transport Surface

Use this page when you need the current exact lookup surface for encrypted
WireGuard transport header candidates.

## Covered Entries

### `transport`

- Protocol:
  `wireguard`
- Aliases:
  `data`, `session`, `wireguard-data`, `wireguard_data`
- Default entry:
  no

## Operational Shape

A type 4 header in either direction qualifies independently. The sample
must contain the receiver index and counter. This subset requires at
least 32 bytes and a length divisible by 16. A 32-byte keepalive has
no inner payload. The phase names `send_transport_data` and
`receive_transport_data` do not establish actual application traffic or
a prior handshake.

For the broader family map, see
[docs/book/reference-wireguard-surface.md](docs/book/reference-wireguard-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `data`
- `session`
- `wireguard-data`
- `wireguard_data`

<!-- gewyvern:entry-aliases:end -->
