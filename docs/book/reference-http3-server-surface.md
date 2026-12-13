# Reference: HTTP/3 Server Surface

Use this page when you need the current exact lookup surface for local
server-side HTTP/3 response behavior.

## Covered Entries

### `server`

- Protocol:
  `http3`
- Aliases:
  none
- Family aliases:
  `http3-server-response`, `h3-server`, `h3_server`
- Default entry:
  no

## Operational Shape

Client request HEADERS must precede local response HEADERS on the same
stream. The server operation `http3_server_response` maps to `server`.
See the [decoded frame requirements](reference-http3-surface.md).

## Operator Reading Order

Read this page after the HTTP/3 family hub when:

- you need the local-server side of the current HTTP/3 family
- you want to distinguish remote request handling from client-originated flows
- you care about response-stream posture before IR lowering

## Stability Notes

The current entry is role-based and intentionally narrow. It captures coarse
server response progression without modeling every HTTP/3 control-stream detail.

For the broader family map, see
[docs/book/reference-http3-surface.md](docs/book/reference-http3-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `h3-server`
- `h3_server`
- `http3-server-response`
- `http3_server_response`

<!-- gewyvern:entry-aliases:end -->
