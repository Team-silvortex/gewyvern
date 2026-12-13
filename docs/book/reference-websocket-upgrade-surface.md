# Reference: WebSocket Upgrade Surface

The `websocket/upgrade` entry watches the HTTP handshake that turns a request/response connection into a WebSocket session.

Family hub: [WebSocket surface](docs/book/reference-websocket-surface.md)

Canonical entry: `upgrade`

## Debugging Focus

- Client sent a version 13 HTTP/1.1 `GET` upgrade with Host and a valid key shape.
- Peer returned `HTTP/1.1 101` with the matching accept value on the same socket.
- Both header blocks must show Connection upgrade and Upgrade websocket.
- Process, route, and TCP lineage are available for correlation.

## Typical Question

Use this entry when the browser or client says the socket never opened, or when a proxy/load balancer may be stripping upgrade semantics.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `handshake`
- `http-upgrade`
- `switching-protocols`
- `websocket-upgrade`
- `websocket_upgrade`
- `ws`
- `ws-upgrade`
- `ws_upgrade`

<!-- gewyvern:entry-aliases:end -->
