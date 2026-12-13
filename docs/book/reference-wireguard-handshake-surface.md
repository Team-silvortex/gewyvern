# Reference: WireGuard Handshake Surface

Use this page when you need the current exact lookup surface for WireGuard
handshake establishment.

## Covered Entries

### `handshake`

- Protocol:
  `wireguard`
- Aliases:
  none
- Default entry:
  yes

## Operational Shape

The current `handshake` flow models:

1. bind the process and resolve the upstream route
2. send a handshake initiation
3. receive a handshake response

An initiation has type 1 and 148 bytes. A response has type 2 and 92
bytes. Compare the sender index at offset 4 of the initiation to the
receiver index at offset 8 of the response, not its own sender index.
Only a later matching reply on the same socket qualifies. This does not
verify a cryptographic handshake. See [header checks](../dsl-reference.md#tunnel-packet-observations).

For the broader family map, see
[docs/book/reference-wireguard-surface.md](docs/book/reference-wireguard-surface.md).
