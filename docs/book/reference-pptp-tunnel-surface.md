# Reference: PPTP Tunnel Surface

This shelf groups PPTP entries that describe the TCP control channel and GRE
data movement.

Read this alongside:

- [docs/book/reference-pptp-surface.md](docs/book/reference-pptp-surface.md)
- [docs/book/reference-gre-tunnel-surface.md](docs/book/reference-gre-tunnel-surface.md)
- [docs/book/reference-protocol-family-shelves.md](docs/book/reference-protocol-family-shelves.md)

## Shelf

- key: `tunnel`
- label: `Tunnel`
- entries: `control`, `data`

## Entries

### `control`

An aligned leading TCP/1723 header must identify a control message with
the PPTP cookie and a known type-specific length. The packet must have
room for the frame. No TCP reassembly, control body decoding or second
frame traversal is performed. A connection transition alone is context.

The runtime phases are:

- `connect_control_channel`
- `send_control_message`
- `receive_control_message`

### `data`

The data predicate checks Enhanced GREv1, not IP protocol 47 alone.
Sequence is required. An acknowledgment changes the PPP offset by four
bytes; an acknowledgment without data is excluded. Neither a control
exchange nor successful delivery follows from a match. See the
[header contract](../dsl-reference.md#tunnel-packet-observations).

The runtime phases are:

- `send_gre_data`
- `receive_gre_data`

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `pptp-control`
- `pptp-data`
- `pptp-gre`
- `pptp-tunnel`
- `pptp_control`
- `pptp_data`
- `pptp_gre`
- `pptp_tunnel`

<!-- gewyvern:entry-aliases:end -->
