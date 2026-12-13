# Reference: GTP-U Liveness Surface

This shelf covers the compact GTP-U liveness path used by the current
protocol standard library.

Read this alongside:

- [docs/book/reference-gtpu-surface.md](docs/book/reference-gtpu-surface.md)
- [docs/book/reference-protocol-family-shelves.md](docs/book/reference-protocol-family-shelves.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Shelf

- key: `liveness`
- label: `Liveness`
- entries: `echo`

## Entry

### `echo`

Accepted family aliases that reach this shelf include `gtp-u` and `gtp_u`.

Use `echo` to ask whether the prepared facts contain a matching exchange.
The `send_echo_request` and `receive_echo_response` phases require complete
GTPv1-U messages on remote UDP/2152, not just two leading bytes. The
unextended header must carry a sequence and zero TEID. A response must
include Recovery. See the [wire subset](../dsl-reference.md#tunnel-packet-observations).

## Boundary

Only a request followed by a matching response on one transport flow
qualifies. The sequence, session, namespace, socket cookie, IP family and
local port must agree. A different sequence leaves the send outstanding.
Retries with the same key do not identify which attempt elicited a reply.

The facts do not identify the remote IP on a shared socket. A pair is
not proof of peer identity, subscriber delivery or tunnel health. A missing
reply in a sample is not proof of a timeout.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `gtp-u`
- `gtp_u`

<!-- gewyvern:entry-aliases:end -->
