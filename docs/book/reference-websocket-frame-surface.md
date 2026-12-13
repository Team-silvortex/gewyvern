# Reference: WebSocket Frame Surface

The `websocket/frame` entry tracks text and binary frame opcodes after a WebSocket session has been established.

Family hub: [WebSocket surface](docs/book/reference-websocket-surface.md)

Canonical entry: `frame`

## Debugging Focus

- Local-to-remote text or binary frames.
- Remote-to-local text or binary frames.
- Require one final text or binary frame, masked from the client and unmasked from the server. Length must match the whole frame. No prior upgrade is inferred.

## Typical Question

Use this entry when the upgrade succeeds but the channel appears one-way, idle, or blocked after setup.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `binary`
- `data`
- `message`
- `text`
- `websocket-frame`
- `websocket_frame`
- `ws-frame`
- `ws_frame`

<!-- gewyvern:entry-aliases:end -->
