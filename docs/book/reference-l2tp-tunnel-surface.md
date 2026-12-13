# Reference: L2TP Tunnel Surface

This shelf groups L2TP entries that describe control-plane tunnel posture and
session traffic.

Read this alongside:

- [docs/book/reference-l2tp-surface.md](docs/book/reference-l2tp-surface.md)
- [docs/book/reference-protocol-family-shelves.md](docs/book/reference-protocol-family-shelves.md)

## Shelf

- key: `tunnel`
- label: `Tunnel`
- entries: `control`, `session`

## Entries

### `control`

The complete L2TPv2 control message must fit the sample. Check the length,
sequence fields and leading mandatory Message Type AVP before walking
the remaining AVP lengths. An empty acknowledgment has no Message Type.
This is a framing check, not validation of each type's required AVPs.

The runtime phases are:

- `send_control_message`
- `receive_control_message`

### `session`

The data path accepts optional Length, Ns/Nr and Offset fields. Both IDs
must be nonzero. The PPP protocol field must be visible after padding,
with or without address/control and protocol field compression. No session
state or inner delivery is inferred. See the [sample bounds](../dsl-reference.md#tunnel-packet-observations).

The runtime phases are:

- `send_session_packet`
- `receive_session_packet`

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `l2tp-control`
- `l2tp-data`
- `l2tp-session`
- `l2tp-tunnel`
- `l2tp_control`
- `l2tp_data`
- `l2tp_session`
- `l2tp_tunnel`

<!-- gewyvern:entry-aliases:end -->
