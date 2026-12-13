# Reference: SSDP Notify Surface

This shelf covers passive SSDP advertisement traffic.

Read this alongside:

- [docs/book/reference-ssdp-surface.md](docs/book/reference-ssdp-surface.md)
- [docs/book/reference-protocol-family-shelves.md](docs/book/reference-protocol-family-shelves.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Shelf

- key: `notify`
- label: `Notify`
- entries: `notify`

## Entry

### `notify`

Accepted entry aliases include `advertise`, `alive`, `byebye`, `ssdp-notify`,
and `ssdp_notify`.

Only an outbound NOTIFY qualifies here. Its multicast HOST must match
the IP family, NT and USN must be compatible, and NTS must be
`ssdp:alive` or `ssdp:byebye`. This is a header observation, not a
device lifecycle verdict.

The runtime phase is:

- `send_notify`

See the [offline sampling limits](../dsl-reference.md#udp-message-observations).


<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `advertise`
- `alive`
- `byebye`
- `ssdp-notify`
- `ssdp_notify`

<!-- gewyvern:entry-aliases:end -->
