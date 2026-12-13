# Reference: CoAP GET Surface

Read this page when the canonical entry is `get`.

Canonical entry:

- `get`

This slice is the default CoAP lookup path:

- observe a version 1 confirmable GET on remote UDP/5683
- observe a matching ACK with code 2.05 Content

The request and reply must carry the same Message ID and token. The
[header check](../dsl-reference.md#udp-message-observations) walks option
boundaries but does not interpret the resource contents.

The `get` entry currently stays canonical without extra entry aliases.

Return to the family hub:

- [docs/book/reference-coap-surface.md](docs/book/reference-coap-surface.md)
