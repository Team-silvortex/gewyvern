# Reference: SSDP Discovery Surface

This shelf covers active SSDP discovery using multicast search traffic.

Read this alongside:

- [docs/book/reference-ssdp-surface.md](docs/book/reference-ssdp-surface.md)
- [docs/book/reference-protocol-family-shelves.md](docs/book/reference-protocol-family-shelves.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Shelf

- key: `discovery`
- label: `Discovery`
- entries: `discovery`

## Entry

### `discovery`

An aligned M-SEARCH needs the multicast HOST for its IP family, the
discovery MAN field, positive MX and a search target. A later 200 OK
must carry a specific ST and compatible USN on the same client socket.
The target must match unless the request used `ssdp:all`. An HTTP
prefix alone is not SSDP evidence.

The runtime phases are:

- `send_search`
- `receive_response`

See the [offline sampling limits](../dsl-reference.md#udp-message-observations).

