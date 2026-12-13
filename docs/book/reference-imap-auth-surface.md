# Reference: IMAP Authentication Surface

Use this page when you need the current exact lookup surface for IMAP login
behavior.

## Covered Entries

### `auth`

- Protocol:
  `imap`
- Aliases:
  `login`
- Default entry:
  yes

### `auth-denied`

- Protocol:
  `imap`
- Aliases:
  `login-denied`
- Default entry:
  no

## Operational Shape

The current authentication family extends the basic IMAP session with a login
request and one of two server outcomes.

### Success Branch

The `auth` entry models:

1. bind the process and resolve the upstream route
2. observe the IMAP socket transition
3. receive the IMAP banner
4. observe a tagged `LOGIN` command header
5. receive `OK` with the same tag

### Denial Branch

The `auth-denied` entry models:

1. bind the process and resolve the upstream route
2. observe the IMAP socket transition
3. receive the IMAP banner
4. observe a tagged `LOGIN` command header
5. receive `NO` with the same tag

Tags match exactly, including case. Only the command and status headers
are classified. Arguments and server text are not interpreted.

## Machine-Readable Surface Semantics

The `protocol_surface("imap", "auth-denied")` contract now publishes
`entry_semantics` so tooling can classify explicit login rejection without
scraping prose.

Current denial semantics:

- `category = failure-path`
- `operator_focus = mailbox login rejection after LOGIN credential exchange`
- `typical_signal = NO`
- `primary_failure_mode = server_denied`
- `primary_failure_detail = access_denied`
- `primary_failure_basis = direct_protocol_signal`

## Operator Reading Order

Read this page after the IMAP family hub when:

- you need to distinguish successful login from denied login
- you want the `login` or `login-denied` alias behavior
- you do not yet care about mailbox selection

## Stability Notes

The current family is outcome-based rather than auth-mechanism-based. It tells
you that `LOGIN` succeeded or failed, not which richer auth extension was used.

For the broader family map, see
[docs/book/reference-imap-surface.md](docs/book/reference-imap-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `imap-auth`
- `imap-auth-denied`
- `imap_auth`
- `imap_auth_denied`
- `login`
- `login-denied`

<!-- gewyvern:entry-aliases:end -->
