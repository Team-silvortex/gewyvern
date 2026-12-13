# Reference: IMAP Select Surface

Use this page when you need the current exact lookup surface for IMAP mailbox
selection behavior.

## Covered Entries

### `select`

- Protocol:
  `imap`
- Aliases:
  `mailbox`
- Default entry:
  no

## Operational Shape

The current `select` flow builds on successful login and then extends it with
mailbox selection:

1. bind the process and resolve the upstream route
2. observe the IMAP socket transition
3. receive the IMAP banner
4. send `LOGIN`
5. receive an OK tagged for LOGIN
6. send `SELECT`
7. receive an OK tagged for SELECT

A duplicate LOGIN completion does not qualify SELECT. This fixture
does not establish which mailbox was selected or inspect its contents.

## Operator Reading Order

Read this page after the IMAP family hub when:

- you need the `mailbox` alias behavior
- you want to distinguish auth-only activity from mailbox selection
- you are validating deeper IMAP session progression before IR lowering

## Stability Notes

The current entry is intentionally narrow. It models successful mailbox
selection, not later fetch, search, or message-state operations.

For the broader family map, see
[docs/book/reference-imap-surface.md](docs/book/reference-imap-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `imap-select`
- `imap_select`
- `mailbox`

<!-- gewyvern:entry-aliases:end -->
