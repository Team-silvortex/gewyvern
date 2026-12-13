# Reference: HTTPS Connect Surface

This shelf covers the HTTPS setup path before the debugger pivots into deeper
TLS interpretation.

Read this alongside:

- [docs/book/reference-https-surface.md](docs/book/reference-https-surface.md)
- [docs/book/reference-tls-surface.md](docs/book/reference-tls-surface.md)
- [docs/book/reference-protocol-reading-companions.md](docs/book/reference-protocol-reading-companions.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Shelf

- key: `connect`
- label: `Connect`
- entries: `connect`

## Entry

### `connect`

Use `connect` when the important first question is:

- “did the client offer HTTP in its TLS ClientHello?”
- “is there more evidence than a TCP/443 state transition?”
- “should the next reading step pivot into `tls client`?”

The runtime phases are:

- `bind`
- `connect`
- `resolve_upstream`
- `send_client_hello`

Only the last is required to qualify. It checks a complete prepared
ClientHello with HTTP ALPN, not just a TLS record type or port.

## Boundary

The [offline classifier](../dsl-reference.md#https-websocket-and-hy2-observations)
cannot prove handshake completion, certificate validity or HTTP traffic.

