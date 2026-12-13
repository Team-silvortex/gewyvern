# Reference: HTTP/3 Request Surface

Use this page when you need the current exact lookup surface for client-side
HTTP/3 request behavior.

## Covered Entries

### `request`

- Protocol:
  `http3`
- Aliases:
  none
- Family aliases:
  `h3-request`, `h3_request`
- Default entry:
  yes

## Operational Shape

Local request HEADERS must precede peer response HEADERS on the same
stream. A later connection close is optional and cannot replace a response.
See the [decoded frame requirements](reference-http3-surface.md).

## Operator Reading Order

Read this page after the HTTP/3 family hub when:

- you are checking whether `http3` resolves to its default request entry
- you want the application-facing view over the underlying QUIC progression
- you care about client request posture rather than local server posture

## Stability Notes

The current entry is client-oriented and intentionally coarse. It models the
request/response progression without unpacking higher-level header semantics.

For the broader family map, see
[docs/book/reference-http3-surface.md](docs/book/reference-http3-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `h3-request`
- `h3_request`

<!-- gewyvern:entry-aliases:end -->
