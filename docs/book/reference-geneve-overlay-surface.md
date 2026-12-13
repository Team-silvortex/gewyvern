# Reference: GENEVE Overlay Surface

This shelf groups GENEVE entries that describe UDP overlay posture and option
metadata.

Read this alongside:

- [docs/book/reference-geneve-surface.md](docs/book/reference-geneve-surface.md)
- [docs/book/reference-protocol-family-shelves.md](docs/book/reference-protocol-family-shelves.md)

## Shelf

- key: `overlay`
- label: `Overlay`
- entries: `encap`, `options`

## Entries

### `encap`

Use `encap` when the important first question is:

- “is this host sending or receiving GENEVE traffic?”
- “which side of the path sees UDP `6081`?”
- “should inner payload diagnosis wait until overlay presence is clear?”

The runtime phases are:

- `send_overlay_packet`
- `receive_overlay_packet`

### `options`

Use `options` when the important first question is:

- “does this GENEVE frame carry option metadata?”
- “could extension TLVs explain forwarding or policy behavior?”
- “is option-bearing traffic directional or missing on one side?”

The runtime phases are:

- `send_optioned_packet`
- `receive_optioned_packet`

## Boundary

The matcher checks every option boundary and the base critical bit before
looking for the inner Ethernet II, IPv4 or IPv6 header. Option data is not
interpreted. A 128-byte prefix may end inside a valid option list. Neither
entry qualifies when the required header is missing.

See the [tunnel predicate](../dsl-reference.md#tunnel-packet-observations).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `geneve-options`
- `geneve-overlay`
- `geneve-tlv`
- `geneve-tunnel`
- `geneve_options`
- `geneve_tlv`
- `geneve_tunnel`
- `optioned-overlay`
- `overlay-options`

<!-- gewyvern:entry-aliases:end -->
