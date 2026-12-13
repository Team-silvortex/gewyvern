# Reference: HTTP/3 Server Close Surface

Use this page when the HTTP/3 server path matters mainly because the local
server emitted a close after request and response handling had already started.

## Covered Entries

### `server-close`

- Protocol:
  `http3`
- Aliases:
  `server-close`, `server_close`, `h3-server-close`, `h3_server_close`,
  `http3-server-close`, `http3_server_close`, `response-close`,
  `response_close`
- Default entry:
  no

## Operational Shape

A local close must follow the request and response on the same stream.
This does not prove that the client received or processed the response.
See the [decoded frame requirements](reference-http3-surface.md).

## Failure Semantics

- `category = failure-path`
- Typical signal:
  `CONNECTION_CLOSE`
- Primary failure mode:
  `local_closed`

For the broader family map, see
[docs/book/reference-http3-surface.md](docs/book/reference-http3-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `h3-server-close`
- `h3_server_close`
- `http3-server-close`
- `http3_server_close`
- `response-close`
- `response_close`
- `server-close`
- `server_close`

<!-- gewyvern:entry-aliases:end -->
