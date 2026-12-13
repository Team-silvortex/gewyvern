# Reference: RADIUS Access Surface

Use this page when you need the current exact lookup surface for a matched
RADIUS Access-Accept header.

## Covered Entries

### `access`

- Protocol:
  `radius`
- Aliases:
  `auth`, `login`, `radius-access`, `radius_access`
- Default entry:
  yes

## Operational Shape

The current `access` flow models:

1. bind the process and resolve the upstream route
2. send an `Access-Request`
3. receive an `Access-Accept`

Require the same client socket and Identifier. This is evidence of an
Accept response shape, not proof of server identity or access granted.

## Operator Reading Order

Read this page after the RADIUS family hub when:

- you want to validate the default `access` entry resolution
- you are distinguishing an Accept header from `denied` or `challenge`
- you care about the accepted response path before IR lowering

For the broader family map, see
[docs/book/reference-radius-surface.md](docs/book/reference-radius-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `auth`
- `login`
- `radius-access`
- `radius_access`

<!-- gewyvern:entry-aliases:end -->
