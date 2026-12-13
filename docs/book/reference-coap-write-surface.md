# Reference: CoAP Write Surface

Read this page when the path mutates server-side resource state.

Canonical entries covered here:

- `post`
- `put`
- `delete`

Current accepted aliases:

- `write`
- `create`
- `update`
- `replace`
- `remove`
- `destroy`

Required request and piggybacked ACK pairs:

- `post`: 2.01 Created
- `put`: 2.04 Changed
- `delete`: 2.02 Deleted

The request and response must agree on Message ID, token and socket.
The response code describes the observed reply, not a verified change
to server state.

Protocol package aliases also remain accepted:

- `coap-post`
- `coap_post`
- `coap-put`
- `coap_put`
- `coap-delete`
- `coap_delete`

Return to the family hub:

- [docs/book/reference-coap-surface.md](docs/book/reference-coap-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `coap-delete`
- `coap-post`
- `coap-put`
- `coap_delete`
- `coap_post`
- `coap_put`
- `create`
- `destroy`
- `remove`
- `replace`
- `update`
- `write`

<!-- gewyvern:entry-aliases:end -->
