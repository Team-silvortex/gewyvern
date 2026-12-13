# Reference: HTTP/3 Close Surface

Use this page when the HTTP/3 path matters mainly because the session ended,
not because the request and response semantics completed cleanly.

## Covered Entries

### `close`

- Protocol:
  `http3`
- Aliases:
  `terminate`, `connection-close`, `connection_close`, `h3-close`, `h3_close`,
  `http3-close`, `http3_close`
- Default entry:
  no

## Operational Shape

A peer close following a local request is a connection-level observation.
It does not prove that the request failed or that no reply arrived.
See the [decoded frame requirements](reference-http3-surface.md).

## Failure Semantics

- `category = failure-path`
- Typical signal:
  `CONNECTION_CLOSE`
- Primary failure mode:
  `peer_closed`

For the broader family map, see
[docs/book/reference-http3-surface.md](docs/book/reference-http3-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `connection-close`
- `connection_close`
- `h3-close`
- `h3_close`
- `http3-close`
- `http3_close`
- `terminate`

<!-- gewyvern:entry-aliases:end -->
