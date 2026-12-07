# Reference: mDNS Query Surface

This shelf covers active local-link multicast name lookup.

Read this alongside:

- [docs/book/reference-mdns-surface.md](reference-mdns-surface.md)
- [docs/book/reference-protocol-family-shelves.md](reference-protocol-family-shelves.md)
- [docs/book/reference-ir-lowering.md](reference-ir-lowering.md)

## Shelf

- key: `query`
- label: `Query`
- entries: `query`

## Entry

### `query`

Use `query` when the important first question is:

- “did this host send a multicast name question?”
- “did any local responder answer?”
- “is the name-resolution issue local-link discovery rather than unicast DNS?”

The runtime phases are:

- `send_query`
- `receive_response`

An outbound zero-ID, zero-flags datagram on UDP 5353 to 5353 qualifies the
query operation; a reply is not required. An inbound zero-ID response with
flags `0x8400` can add a response stage, but cannot by itself qualify a query
or prove which question it answered.

