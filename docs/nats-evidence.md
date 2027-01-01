# Diagnose Saved Core NATS Exchanges

Available since Gewyvern 2.9.3.

**Did the requester receive an answer, or did a responder only publish one?**
Start with the file you have. Neither command opens a network connection,
loads collector configuration, or changes the file.

| Input | What the reader can answer |
| --- | --- |
| [Saved delivery sizes](fixtures/nats-evidence-backend-synthetic.json), `nats_core_messages` v1 from [capture-nats](live-nats.md) | How many complete MSG and HMSG frames, how many empty payloads, and where did framing or coverage fail? |
| [Independent ordered trace](fixtures/nats-evidence-requests-synthetic.json), `nats_core_exchange_trace` v1 | Which subscriptions received copies, which queue member was observed, and which response reached the originating connection? |

```sh
gewyvern evidence nats --report docs/fixtures/nats-evidence-backend-synthetic.json
gewyvern evidence nats --report docs/fixtures/nats-evidence-fanout-synthetic.json
gewyvern evidence nats --report docs/fixtures/nats-evidence-requests-synthetic.json --json
```

## Follow One Reply

In the [request example](fixtures/nats-evidence-requests-synthetic.json),
`exchange_summary.requests[1]` points to publication 1 at order 11.
The response at order 15 reached a different connection at 16, then
two matching subscriptions on the requester at 17 and 18. Look at
`publishes[2].delivery_orders`: three deliveries, **one** distinct
response received by that requester. Its first receipt is 17.

The earlier request at 10 received two different responses at 20 and 22.
A plain publish at 23 uses the same reply subject but is not classified as
a response. The other two requests show a no-responders notification at 26
and an explicit timeout at 28. A late reply at 30 remains visible without
reversing the timeout. A request without a terminal observation is pending,
not a timeout.

## Follow One Fanout

In the [fanout example](fixtures/nats-evidence-fanout-synthetic.json),
publication 10 has four linked deliveries:

- Orders 11 and 14: two matching ordinary subscriptions on connection 1.
- Order 12: queue 7 on connection 1. The next publish goes to a different
  member of queue 7, on connection 2.
- Order 13: a separate copy for queue 9 on connection 3.

The three publications have 4, 4 and 2 observed recipients respectively.
The text preview shows up to three publications, prioritizing fanout,
and the first four recipients per publication. Use `--json` for every link.
No delivery is inferred for unseen subscribers. Use the
[SID reuse example](fixtures/nats-evidence-epochs-synthetic.json) to see
a second member of the same group, a repeat to one SID, and stale events
after unsubscribe. These are gaps in the evidence, not a claim that the
server duplicated a message.

## Compare Client Completions

In this checkout, use an ordered exchange trace. A delivery-size
capture lacks requester links: either option alone or both together
give an input error (exit 2), not a comparison against zero.

```sh
gewyvern evidence nats --report docs/fixtures/nats-evidence-requests-synthetic.json --client-completed 3 --client-received-replies 3
gewyvern evidence nats --report docs/fixtures/nats-evidence-reuse-synthetic.json --client-completed 1 --client-received-replies 1 --json
```

The first example's two threes count **different things**:

- `--client-completed`: two answered requests plus one explicit
  no-responders (503) outcome. Neither a local timeout nor a pending
  request is a completed exchange. Multiple replies answer one request.
- `--client-received-replies`: three distinct, on-time response
  publications observed on the requesting connection (orders 17, 20
  and 22). Exclude the extra subscription copy at 18, the 503 and the
  late receipt at 30. Publishing a response alone does not count.

In the second example both [comparisons](cli-recipes.md#compare-client-completions)
agree, but exit 3 remains. For request 11, publication 12 reached
another connection at 13. We do not know whether the requester received
it. Do not infer capture loss from that absence.

## Supply A Trace

Here is one complete request. Two connections both use SID alias 1.
The numeric tokens preserve subject equality and boundaries without
storing any subject names.

```json
{
  "schema_version": 1,
  "kind": "nats_core_exchange_trace",
  "connections": [
    {"events": [
      {"order":1,"frame":{"type":"subscribe","sid":1,"filter":[9,"*"]}},
      {"order":3,"frame":{"type":"publish","subject":[1],"reply_subject":[9,4],"payload_bytes":3}},
      {"order":6,"frame":{"type":"message","sid":1,"subject":[9,4],"publish_order":5,"payload_bytes":2}}
    ]},
    {"events": [
      {"order":2,"frame":{"type":"subscribe","sid":1,"filter":[1],"queue":7}},
      {"order":4,"frame":{"type":"message","sid":1,"subject":[1],"publish_order":3,"reply_subject":[9,4],"payload_bytes":3}},
      {"order":5,"frame":{"type":"response","subject":[9,4],"payload_bytes":2}}
    ]}
  ]
}
```

Use one routing domain and one row per connection lifetime. Numbers are
unsigned 32-bit trace-local aliases, not wire identifiers. Keep subject
tokens and queue aliases consistent across rows. SID aliases are local to
a connection. `order` is an independently established, globally unique
unsigned 32-bit sequence, strictly increasing within each row. It need not
be contiguous. Do not derive it by sorting unrelated clocks. A connection
row may contain orders both before and after another row's events.

A subject is an array of 1 to 32 numeric tokens. Only a subscription
filter may also contain `"*"` for one token or a final `">"` for one
or more tokens. `[1,">"]` does not match `[1]`. Omit optional fields;
do not use null. The following are normalized observations, not wire verbs.

| Frame | Metadata and interpretation |
| --- | --- |
| `subscribe` | `sid`, `filter`, optional `queue` for queue membership. `epoch` defaults to 0 on all SID-bearing frames. Increment it on SID reuse. A new epoch without an observed end leaves a gap. Keep delayed events in their old epoch. |
| `unsubscribe` | `sid`. Without a limit, end that subscription. Optional positive `max_messages` is a lifetime total, including deliveries already observed, not an additional allowance. Use observed subscription boundaries, not a guess at when cancellation took effect. |
| `publish` | `subject`, `payload_bytes`, optional `header_bytes`. Include `reply_subject` for a request. A plain publication is never promoted to a response by subject alone. |
| `response` | Independently identified reply publication with `subject` and sizes. Link by exact reply subject only when one preceding request used it. Otherwise include the original publication's `request_order`. A wrong reference never falls back to a subject match. |
| `message` | `sid`, `subject`, sizes and the observed `reply_subject` if present. Supply `publish_order` only from independent evidence. The prior publication must agree on subject, reply and both sizes. Without it the subscription can still be identified; the publication is unresolved. |
| `no_responders` | An independently identified server notification on the requesting connection: `sid`, inbox `subject`, `request_order`, `status: 503`, `payload_bytes: 0` and at least 16 `header_bytes`. Not inferred from header size, silence or arbitrary application headers. |
| `timeout` | Local evidence from the requester with `request_order`. Not a statement about whether the service ran. |

See [Core NATS client protocol](https://docs.nats.io/reference/protocols/client),
[subjects](https://docs.nats.io/learn/core-nats/subjects-and-wildcards),
[queue groups](https://docs.nats.io/learn/core-nats/queue-groups),
[request-reply](https://docs.nats.io/learn/core-nats/request-reply) and
[scatter-gather](https://docs.nats.io/learn/core-nats/scatter-gather).

## Read The Result

`--json` emits `nats_evidence` v1. `totals.messages` counts all observed
MSG and HMSG frames including HMSG status notifications. `header_messages`
and `empty_payloads` are subsets. An empty payload and no message are
different. An INFO-only complete capture can have zero events. A saved
capture never supplies `exchange_summary`, even when its metadata includes
a narrative or a summary. A nonzero gap counter still matters when no
connection row survived.

For a trace, follow zero-based indexes in
`observations[c].events[j]` to `exchange_summary.subscriptions`,
`publishes` and `requests`. The arrays follow global order, not connection
row order. A request references its originating publication by `publish_index`.

- `subscriptions[i].delivery_orders` records matching SID/epoch/filter
  observations, including notifications and messages with missing publication
  evidence. This is the count used for auto-unsubscribe.
- `publishes[i].delivery_orders` only records admitted publication links.
  A given publication contributes at most one per ordinary subscription
  and one per queue alias. The first observed link is retained. A conflict
  remains in the event log with an issue, not an extra successful link.
  `unlinked_messages` excludes the separate no-responders notification.
- `requests[i].response_publish_orders` names linked response publications.
  `reply_orders` and `late_reply_orders` count only the first observed copy
  of each such publication on the requester's connection. A notification
  seen on two matching subscriptions can give two `no_responder_orders`
  but only one request outcome. A response contradicting that status
  is a gap. These observations do not prove application processing.

The [inbox reuse example](fixtures/nats-evidence-reuse-synthetic.json)
includes a timeout followed by a second request on the same reply subject.
Order 5 stays ambiguous. Orders 7 and 9 explicitly name the earlier and
later request; deliveries 8 and 10 are late and current respectively.
The requester at 11 remains pending even though another connection
received its response.

| Exit | Meaning |
| --- | --- |
| 0 | Observed, including a confirmed negative status or an explicit timeout. Not proof every subscriber received a message. |
| 3 | Gaps, count mismatch or no observations. Read the report on stdout, including `gap_connection_indexes`, counters and event issues. |
| 2 | Invalid input or options. No partial stdout. JSON stderr uses `evidence_nats_options_invalid`, `evidence_nats_read_failed` or `evidence_nats_report_invalid`. |

Limits: regular non-symlink UTF-8 JSON up to 2 MiB, 64 connections,
32 deliveries per capture row or 256 events per trace row. Each message
or publication has up to 1 MiB of combined payload and headers; a present
header uses 12 to 2,047 bytes. Do not include content, header values,
addresses, credentials, subject strings, queue names or real SIDs.
This is not subject rewriting, multi-account routing, JetStream, a
live request correlator or a delivery guarantee.

Rust API: `gewyvern::evidence::nats::diagnose(&str)`.
See [reader tests](../tests/nats_evidence_tdd.rs),
[CLI tests](../tests/machine_error_contract_tdd/nats_evidence.rs) and the
[offline benchmark](performance-baselines.md#saved-core-nats-reader).

## Maintaining The Routing Rules

Edit [routing.gewy](../src/evidence/nats/routing.gewy) and rebuild. The
[compiled selector](gewylang-contract.md#compiled-guard-dispatch) receives
validated facts, not subjects, queue names or a program from the report.

| Rule | When the host may apply it |
| --- | --- |
| `message` | Count header and empty-payload subsets on either input. Sizes alone never create a request. |
| `resolve` | Select `request_order` for an explicit reference, never fall back to the inbox. Otherwise use a unique `timeline_inbox`; reuse stays ambiguous even after timeout. |
| `subscribe`, `advance` | Bind a connection-local SID with `replace`. Replacing an existing owner requires a strictly newer epoch. Cancellation or reaching a delivery limit retires the subscription without erasing its epoch. |
| `claim` | Distinguish a repeated delivery to the same subscription from deliveries to competing members of one queue. A 503 uses the same exclusivity checks but earns no PUB delivery count. |
| `link` | Check a response publication or a linked delivery against the existing request state. A delivery of the original request after a no-responders notification is also contradictory. |
| `receipt` | Count only the first copy of each linked response on the requester. A receipt after a timeout stays late, even if publication preceded the timeout. |
| `finish` | An explicit timeout or validated 503 notification, **not** end of input. A 503 requires no delivery of the request and no linked response. A repeated notification must still pass the subscription and queue checks. |
| `summary` | Count each request once after all connections have been processed. A pending request marks its origin as a gap. |

The [generated indexes](gewylang-contract.md#generated-indexes) key SIDs by
connection, remember inbox reuse for the whole timeline, and separately
claim a recipient or queue group for one publication order. An explicit
request order still searches the sorted evidence, not the inbox. The
[host](../src/evidence/nats/request.rs) checks identity witnesses, preserves
the first terminal order and records the original event positions. The
[rule substitution tests](../src/evidence/nats/policy/tests.rs) check that
a classification change cannot manufacture a delivery or redirect an inbox.
Run `cargo dev test evidence nats` for the Rust host, then
`cargo test --locked -p gewyvern --test nats_evidence_tdd` for product integration.
