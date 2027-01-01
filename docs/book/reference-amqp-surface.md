# Reference: AMQP Protocol Surface

Use this page when you want the AMQP portion of the built-in protocol shelf as
stable lookup material instead of a tutorial.

This shelf groups the current AMQP coverage into four narrower
operator-facing surfaces:

- connection start and negotiation
- session flow
- publish flow
- consume flow

## What This Shelf Covers

The current built-in AMQP family models a staged broker conversation:

- establish the AMQP socket
- send the protocol header
- receive `start`
- send `start-ok`
- publish or consume over the established session

The [offline checks](../protocol-capability-map.md#broker-and-coordination-evidence)
use [AMQP 0-9-1](https://github.com/rabbitmq/amqp-0.9.1-spec/blob/main/xml/amqp0-9-1.xml)
method frames on TCP 5672. Both class and method IDs must match.
The start path requires the `AMQP` prefix, Start and Start-Ok in order.
Publish requires Publish then Ack; consume requires Consume then Deliver.
These are ordered markers on a flow, not channel or delivery-tag matches.
An unconfirmed publish stays visible in the stages without qualifying
the publish pair in `protocol_ir`.

For channel lifetimes, delivery tags and redelivery links, use the
[offline AMQP 0-9-1 reader](../amqp-evidence.md). It requires a separate
ordered metadata trace; the prepared markers cannot generate that input.

Across the subpages, the lookup contract focuses on:

- canonical entry names
- accepted aliases
- coarse request/response shape
- operator reading order
- validation and lowering posture

## Family Aliases

The current registry also accepts these family-level spellings for AMQP entry
selection:

- `amqp-consume`
- `amqp-auth-denied`
- `amqp-publish`
- `amqp-session`
- `amqp-start`
- `amqp_auth_denied`
- `amqp_consume`
- `amqp_publish`
- `amqp_session`
- `amqp_start`

Default entry: `session`

## AMQP Surface Map

### Start And Negotiation

- [docs/book/reference-amqp-start-surface.md](reference-amqp-start-surface.md)
  Protocol header, `start`, and `start-ok` negotiation flow.

Typical entries:

- `start`
- `auth-denied`
- `amqp-auth-denied`

### Session

- [docs/book/reference-amqp-session-surface.md](reference-amqp-session-surface.md)
  Startup followed by publish and acknowledgement markers.

Typical entries:

- `session`

### Publish

- [docs/book/reference-amqp-publish-surface.md](reference-amqp-publish-surface.md)
  Publish request and broker acknowledgement flow.

Typical entries:

- `publish`

### Consume

- [docs/book/reference-amqp-consume-surface.md](reference-amqp-consume-surface.md)
  Consumer registration and delivery flow.

Typical entries:

- `consume`

## Reading Order

If you are validating current AMQP support, the shortest useful order is:

1. [docs/book/reference-protocol-surface.md](reference-protocol-surface.md)
2. [docs/book/reference-amqp-surface.md](reference-amqp-surface.md)
3. one narrower AMQP subpage for the flow you care about
4. [docs/book/reference-ir-lowering.md](reference-ir-lowering.md)

## Stability Note

This page is the lookup hub for the AMQP family in the current `2.10.x` line.
New AMQP command families should prefer landing behind this shelf instead of
being linked from multiple higher-level pages independently.
