# Reference: CoAP Surface

Read this page after the generic protocol surface when the runtime path is a
CoAP request/response exchange over UDP.

Use it for:

- `coap` family lookup
- default entry selection for `get`
- separating read-style lookup from write-style resource mutation
- package aliases such as `coap-post`, `coap_post`, `coap-put`, `coap_put`, `coap-delete`, and `coap_delete`

Primary subpages:

- [docs/book/reference-coap-get-surface.md](docs/book/reference-coap-get-surface.md)
- [docs/book/reference-coap-write-surface.md](docs/book/reference-coap-write-surface.md)

Current canonical entries:

- `get` as the default entry
- `post`
- `put`
- `delete`

Default entry: `get`

These [offline fixtures](../protocol-capability-map.md#udp-message-evidence)
pair a confirmable request with its piggybacked acknowledgment on one
client socket. Both Message ID and token must match. This subset does
not handle a separate response after an empty ACK or verify the peer.

Read in this order:

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-coap-surface.md](docs/book/reference-coap-surface.md)
3. one exact CoAP subpage
4. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
