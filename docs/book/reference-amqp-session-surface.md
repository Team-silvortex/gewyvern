# Reference: AMQP Session Surface

Use this page when you need the current exact lookup surface for AMQP session
setup flow.

Family hub: [AMQP surface](docs/book/reference-amqp-surface.md)

## Canonical Entry

### `session`

Aliases:

- `connect`

Protocol aliases:

- `amqp-session`
- `amqp_session`

Intent:

- establish the AMQP socket
- send the protocol header
- receive `start`
- send `start-ok`
- observe a publish followed by an acknowledgement

## Response Shape

1. process binding
2. route resolution
3. AMQP socket connect and establish
4. protocol header, connection.start and connection.start-ok
5. basic.publish followed by basic.ack

`session` requires the last two groups in order on the same flow. It does
not check connection.open or channel.open. Use the sibling
[AMQP publish surface](docs/book/reference-amqp-publish-surface.md) when the
question is specifically about `basic.publish` and broker acknowledgement.

## Operator Reading Order

If you are reviewing AMQP session coverage, read it in this order:

1. `start`
2. `session`

That sequence keeps negotiation context in front of the reusable broker session
path.

## Validation Surface

This surface is intended to validate and lower through the standard built-in
registry path:

- `amqp` family resolution
- canonical entry/alias normalization
- package load from the selected entry directory
- lowering into program and reason rules

For the broader family map, see
[docs/book/reference-amqp-surface.md](docs/book/reference-amqp-surface.md).

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `amqp-session`
- `amqp_session`
- `connect`

<!-- gewyvern:entry-aliases:end -->
