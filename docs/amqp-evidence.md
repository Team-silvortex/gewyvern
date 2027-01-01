# Diagnose Saved AMQP 0-9-1 Exchanges

Available since Gewyvern 2.9.3.

**Which message did this ACK settle?** The sender matters as much as the
tag. In the same channel, a publisher can be waiting for confirm 1 while
a consumer owes an acknowledgement for delivery 1. They are separate.

Use an ordered, independently decoded metadata trace. This command does
not start a collector, open a broker connection, publish or requeue
anything.

```sh
gewyvern evidence amqp --report docs/fixtures/amqp-evidence-channels-synthetic.json
gewyvern evidence amqp --report docs/fixtures/amqp-evidence-redelivery-synthetic.json --json
```

## Follow One Confirmation

In the [channel example](fixtures/amqp-evidence-channels-synthetic.json),
find `observations[0].events[15]`. It is a broker ACK through sequence 3
on channel 1. Its `request_indexes` are **[2, 7]**, not three requests:

- Sequence 2 was confirmed separately at event 12.
- Request 2, sequence 1, was **returned** at event 14 and confirmed at
  event 15. A positive confirm does not establish routing or consumption.
- Request 7, sequence 3, gets its first confirm here. A client ACK at
  event 16 instead covers deliveries **[4, 9]**. Channel 2 and the
  second connection have their own numbers.

Across the file, seven publishes yield four positive confirms, two
negative confirms and one publish with confirms disabled. Broker NACKs
are not consumer requests to requeue.

## Follow One Redelivery

The [requeue example](fixtures/amqp-evidence-redelivery-synthetic.json)
contains nine deliveries. The client ACKs three, NACKs three and rejects
two individually. The remaining delivery is automatic, with no client
ACK expected. Three dispositions request requeue. Four deliveries carry
the redelivered flag; only three have an independently supplied link.

In `exchange_summary.requests[3]`, follow `redelivered_as_request_index`
to request 8 on channel 2. Request 9 also has the flag, **not** the
link. A single bulk NACK at event 10 covers requests 4 and 6. One links
to another attempt on the same channel, the other to a new connection.
A request to requeue is not a receipt. A request **not** to requeue
does not prove deletion or dead-letter storage.

## Compare Client Completions

In this checkout, compare items, not frames. Use either count or both
from the same connections and channel lifetimes:

```sh
gewyvern evidence amqp --report docs/fixtures/amqp-evidence-channels-synthetic.json --client-completed 6 --client-settled-deliveries 3
gewyvern evidence amqp --report docs/fixtures/amqp-evidence-redelivery-synthetic.json --client-completed 0 --client-settled-deliveries 8 --json
```

- `--client-completed` counts **publishes** with a linked broker ACK
  or NACK (`confirmed + publish_nacked`). A return alone, disabled
  confirms and ConsumeOk never settle a publish. The first example
  counts six, not seven and not just the four positive confirms.
- `--client-settled-deliveries` counts **manual deliveries** with a
  linked client ACK, NACK or Reject. In the second example that is
  3 + 3 + 2, excluding one automatic delivery. A requeue request
  does not establish redelivery.

For a bulk ACK, check the event's `request_indexes` before adding
anything: each linked item counts once. The [two checks](cli-recipes.md#compare-client-completions)
are independent. Even matching counts of 2 and 1 in the
[reopened channel](fixtures/amqp-evidence-epochs-synthetic.json) leave
exit 3: two requests closed unresolved. That is not a packet-loss count.

## Supply A Trace

Here is a complete `amqp091_exchange_trace` v1. Both tag spaces contain
1. The client rejects a delivery before the broker confirms the publish.
The two observations have no proven message identity in common.

```json
{
  "kind": "amqp091_exchange_trace",
  "schema_version": 1,
  "connections": [{"events": [
    {"channel":1,"frame":{"type":"basic_consume","consumer_index":7,"no_ack":false,"no_wait":true}},
    {"channel":1,"frame":{"type":"basic_publish","confirm_mode":true,"publish_sequence":"1","mandatory":true}},
    {"channel":1,"frame":{"type":"basic_deliver","consumer_index":7,"delivery_tag":"1","redelivered":false}},
    {"channel":1,"frame":{"type":"basic_reject","delivery_tag":"1","requeue":true}},
    {"channel":1,"frame":{"type":"basic_ack","from":"broker","delivery_tag":"1","multiple":false}},
    {"channel":1,"frame":{"type":"basic_deliver","consumer_index":7,"delivery_tag":"2","redelivered":true,
      "redelivery_of":{"connection_index":0,"event_index":2}}},
    {"channel":1,"frame":{"type":"basic_ack","from":"client","delivery_tag":"2","multiple":false}}
  ]}]
}
```

Use one row per connection lifetime and interleave both senders in
observed order. An event contains a positive 16-bit `channel`, an optional
unsigned 32-bit `epoch` (default 0) and a named `frame` object. All
indexes are zero-based. Assign a higher epoch **on reuse of the same
channel number**. Keep the old epoch on any delayed observation from
that lifetime. Never merge independent captures by tag or timestamp.
An observed close leaves pending requests `closed_unresolved`. Seeing a
new epoch without the close leaves them `superseded` with no close index.
Both cases preserve the gap and isolate the replacement.

| Frame type | Required evidence |
| --- | --- |
| `basic_publish` | `mandatory` and independently observed `confirm_mode`. In confirm mode include the producer's positive `publish_sequence`. It is not a Basic.Publish wire field. A missing sequence leaves a gap. Omit it when confirms are off. |
| `basic_return` | Positive 16-bit `reply_code`. Only an explicit `publish_event_index` can link a prior mandatory publish on this connection and channel lifetime, before a confirm. There is no FIFO guess. |
| `basic_consume` | `consumer_index` is a trace-local unsigned 32-bit alias for one subscription, never a real tag. Include `no_ack` and `no_wait`. Do not reuse an alias in a channel lifetime. |
| `basic_consume_ok` | The same `consumer_index`. Unless `no_wait` is true, this must precede deliveries. No-wait does not fabricate a ConsumeOk. |
| `basic_deliver` | `consumer_index`, positive `delivery_tag` and `redelivered`. If the flag is true the observer may also supply `redelivery_of` as described below. |
| `basic_ack`, `basic_nack` | `from` is `broker` for publisher confirms, `client` for delivery dispositions. Include `delivery_tag` and `multiple`. For NACK include `requeue`; it is ignored on the broker side. |
| `basic_reject` | Client-only, one positive `delivery_tag` and `requeue`. No `multiple`. |
| `channel_close` | End of this channel lifetime. No additional fields. Open requests become unresolved, not confirmed, rejected or automatically linked to later attempts. |

Supply tags and sequences as unsigned 64-bit integers or canonical decimal
strings. Output always uses strings, including above 2^53. The client-only
exception to positive tags is `"0"` with `multiple: true`: settle all
observed outstanding manual deliveries on that channel, across consumers.
Nonzero ranges require a pending endpoint and include outstanding entries
through that endpoint, excluding earlier individual settlements. Invalid
endpoints never clear a prefix. Allocation must increase in each tag space;
confirms can arrive out of order.
An independently linked return remains visible even if the observer
missed the publisher sequence. It does not fill that confirmation gap.

A `redelivery_of` object points to the earlier **delivery**, not its
NACK or Reject. Use `connection_index` and `event_index`. It must already
have a linked client disposition with `requeue: true`. List predecessor
connections first for cross-connection links. This ordering is not a
global clock. Do not infer links from flags, equal tags or equal content.
Only one immediate successor can claim a particular attempt; further
requeues should reference the new attempt.

## Read The Result

`--json` emits `amqp_evidence` v1. `totals` counts input methods, including
unmatched frames. `exchange_summary` counts their effects on **observed
requests**. Therefore one ACK frame can settle many requests.

- `observations[connection_index].events[event_index]` preserves the frame,
  linked `request_indexes` and any `issues`. An unmatched frame never
  borrows a request from another channel.
- `exchange_summary.requests` has one entry per admitted publish,
  subscription or delivery. Its `request_at` is the source position.
  Response, return and close indexes are local to that connection.
  Delivery `consume_request_index` and redelivery links are report-wide.
- Compare `confirmed` with `confirmed_returns`, `delivery_acked` with
  `auto_ack`, and `requeue_requested` with `linked_redeliveries`. A
  client ACK is observed client intent, not proof of application commit
  or durable broker state.

| Exit | Meaning |
| --- | --- |
| 0 | Observed, including negative outcomes and no-reply modes. |
| 3 | No requests, trace gaps or a count mismatch. Read stdout. Try the [gap example](fixtures/amqp-evidence-gaps-synthetic.json). |
| 2 | Input error. No partial stdout. JSON stderr uses `evidence_amqp_options_invalid`, `evidence_amqp_read_failed` or `evidence_amqp_report_invalid`. |

The file must be regular, non-symlink, UTF-8 JSON no larger than 2 MiB,
with at most 64 connections and 256 events per connection. Omit optional
fields instead of writing null. No bodies, headers, queue names, routing
keys, credentials, consumer tags or error text. This is not AMQP 1.0,
transactional commit, Basic.Get, a live decoder or an upgrade of the
[prepared method markers](book/reference-amqp-surface.md).

Protocol references: [RabbitMQ confirms](https://www.rabbitmq.com/docs/confirms),
[negative acknowledgements](https://www.rabbitmq.com/docs/nack),
[channels](https://www.rabbitmq.com/docs/channels) and the
[extended AMQP 0-9-1 methods](https://github.com/rabbitmq/amqp-0.9.1-spec/blob/main/xml/amqp0-9-1.extended.xml).
Rust API: `gewyvern::evidence::amqp::diagnose(&str)`.
See [reader tests](../tests/amqp_evidence_tdd.rs),
[CLI contract tests](../tests/machine_error_contract_tdd/amqp_evidence.rs)
and the [offline reader benchmark](performance-baselines.md#saved-amqp-reader).

## Maintaining the settlement rules

[settlement.gewy](../src/evidence/amqp/settlement.gewy) defines the offline decisions.
A broker ACK settles a publication, not a delivery with the same number.
The policy projects confirm mode, no-wait and automatic acknowledgements,
negative dispositions and retirement. The [tag lanes](../src/evidence/amqp/lane.rs)
validate ranges and settle each outstanding request at most once.

Use `cargo dev check evidence amqp` to preflight the rules and
`cargo dev test evidence amqp` for the [Rust bindings](../src/evidence/amqp/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test amqp_evidence_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.
