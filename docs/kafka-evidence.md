# Diagnose Saved Kafka Produce Exchanges

Available since Gewyvern 2.9.2.

**Which partition was acknowledged? Did the producer retry the same batch?**
Use a redacted, independently decoded Produce trace. Nothing connects to
Kafka, starts a collector or retries a send.

```sh
gewyvern evidence kafka --report docs/fixtures/kafka-evidence-produce-synthetic.json
gewyvern evidence kafka --report docs/fixtures/kafka-evidence-retry-synthetic.json --json
```

## Follow One Batch

The [mixed example](fixtures/kafka-evidence-produce-synthetic.json) has
four requests but only three replies. The request with `acks=0` does not
require one. Look under `exchange_summary.requests`:

| Index | Connection / ID | Result |
| ---: | --- | --- |
| 0 | 0 / 40 | Partial success. Two leader acknowledgements. Topic 0, partition 1 reports error 6. |
| 1 | 0 / 41 | No acknowledgement requested. Six records sent, delivery unconfirmed. |
| 2 | 0 / 42 | Errors 20 and 87. The first reports insufficient replicas **after** append. The second identifies a validation problem, not seven other successful records. |
| 3 | 1 / 40 | Three all-ISR acknowledgements. Two batches are explicit retries and one is a new send. |

Request 0's second partition is **batch 1**. Follow
`exchange_summary.batches[1].attempts` from request 0, partition-list index
1, to request 3, partition-list index 0. The retry was acknowledged.
The original error is still there. The same correlation ID on a different
connection is not what links them.

There are nine partition attempts, seven logical batches and five
acknowledged batches covering 19 records. The [late reply example](fixtures/kafka-evidence-retry-synthetic.json)
has two positive replies for the same four-record batch. It counts four
records, not eight. A separate batch gets errors 7 and 46. This reader
retains the broker codes; it does not imitate a producer's completion policy.

## Compare Client Completions

Compare the same connections and time window. Use either option or both:

- `--client-completed N` counts **Produce attempts** with an exact partition
  match, including partial success, all errors and matched late replies.
  Exclude `acks=0`, unanswered timeouts, pending or ambiguous attempts and
  responses with missing or extra partitions. Do not use application callbacks
  that hide retries or discard late replies.
- `--client-acknowledged-batches N` counts **logical batches** with at least
  one positive partition acknowledgement. Linked retries cannot add a second
  acknowledgement to this total. A matched partition in an incomplete reply
  can still confirm its batch. A retry with an invalid link cannot.

```sh
gewyvern evidence kafka --report docs/fixtures/kafka-evidence-produce-synthetic.json --client-acknowledged-batches 5
gewyvern evidence kafka --report docs/fixtures/kafka-evidence-retry-synthetic.json --client-completed 4 --client-acknowledged-batches 1 --json
gewyvern evidence kafka --report docs/fixtures/kafka-evidence-gaps-synthetic.json --client-completed 2 --client-acknowledged-batches 1
```

The first two exit 0. In the retry trace the late reply and retry reply
complete two attempts for **one** acknowledged batch. The other two
attempts returned errors. The last example agrees on both counts but
exits 3. Inspect the missing partition, the extra partition at
`connections[0].events[2].partitions[2]` and the changed retry record count.
These are trace gaps, not collector loss measurements. This reader accepts
no capture counters.

The [request check](cli-recipes.md#compare-client-completions) and
`batch_ack_check` appear only when requested. The latter contains
`client_acknowledged_batches`, `observed_acknowledged_batches`,
`relation` and `absolute_difference`. Either mismatch exits 3; a difference
is not a count of lost batches or records.

## Supply A Trace

`kafka_produce_exchange_trace` v1 is a projection of observed events,
not raw Kafka frames, client logs or a capture format. Here is a complete
example with two partitions in reverse response order:

```json
{
  "kind": "kafka_produce_exchange_trace",
  "schema_version": 1,
  "connections": [{"events": [
    {"type":"produce_request","correlation_id":10,"acks":-1,"partitions":[
      {"topic_index":0,"partition":2,"record_count":5},
      {"topic_index":0,"partition":3,"record_count":2}
    ]},
    {"type":"produce_response","correlation_id":10,"partitions":[
      {"topic_index":0,"partition":3,"error_code":6},
      {"topic_index":0,"partition":2,"error_code":0,"base_offset":41}
    ]},
    {"type":"produce_request","correlation_id":11,"acks":-1,"partitions":[
      {"topic_index":0,"partition":3,"record_count":2,
       "retry_of":{"connection_index":0,"event_index":0}}
    ]},
    {"type":"produce_response","correlation_id":11,"partitions":[
      {"topic_index":0,"partition":3,"error_code":0,"base_offset":9}
    ]}
  ]}]
}
```

Expect one partial request, one fully acknowledged request and **seven**
records in two acknowledged batches.

- Use one row per connection lifetime. Keep events in observed socket
  order. All array indexes are zero-based. `correlation_id` is signed
  32-bit. Identify Produce independently; an inbound Kafka header does
  not identify the API. Do not relabel other API responses as Produce.
- Use stable trace-local unsigned 32-bit `topic_index` aliases instead
  of names or UUIDs. Do not reuse an alias for different topics. Pair it
  with the nonnegative signed 32-bit `partition` number, never list order.
- A `produce_request` has `acks` of 0 (none), 1 (leader) or -1 (all
  in-sync replicas), and one or more partition entries. Each represents
  **one** observed batch with a positive signed 32-bit `record_count`.
  Do not split an aggregate result into invented per-batch replies.
- A `produce_response` has one signed 16-bit `error_code` per reported
  partition. Zero acknowledges that attempt. Optional `base_offset` is
  an integer from -1 through the signed 64-bit maximum, emitted as an
  exact decimal string. The offset is not a success flag or identity.
  Optional `record_error_count` counts reported offenders, not losses;
  it cannot exceed a matched batch size or be positive on success.
- A `client_timeout` needs both `correlation_id` and
  `request_event_index` of the pending send on that connection. Use it
  only for an observed timeout. Silence is pending, not a timer. A broker
  response with code 7 is different from this client observation.

## Association And Retries

A response matches one outstanding ID on its own connection. Completed
IDs may be reused. An observed client timeout keeps the ID outstanding
so a late response still has a destination. Overlapping requests expecting
replies for the same ID make that ID ambiguous for the rest of the
connection. A different ID or connection is independent. A response
inversion flags a gap without moving replies to the head of the queue.
A duplicate without a pending send cannot patch an earlier incomplete
response. The reader cannot detect a duplicate disguised as a valid
response after ID reuse; retain the original event order.

Mark a retry **only** when the observer knows the exact preceding send.
`retry_of` points to a request event earlier in the same row or in an
earlier row. For cross-connection links, list the predecessor row first.
This does not establish a clock order between sockets. The topic alias,
partition and count must agree. A stale fork, absent predecessor or
mismatched count leaves the new attempt visible with `retry_issue` and
no `batch_index`. It does not create a new logical batch. Without a
reference every send is a separate root, even for equal counts or offsets.
Use a new trace if the observer cannot preserve these identities.

## Read The Result

`--json` emits `kafka_evidence` v1:

- `totals` and `observations` preserve event counts and sanitized metadata,
  including orphan replies. Each linked event has a global `request_index`.
- `exchange_summary.requests` gives `request_at`, `timeout_event_index`
  and `response_event_index`. Follow each `response_partition_index`
  into that event's partition list. `error.retriable` is the protocol
  table classification, not advice or an observed retry. Unmapped
  nonzero codes retain their number with null name and retriability.
- `partial_success` requires a complete partition match with both zero
  and nonzero codes. Missing or extra keys mean `incomplete`, not partial
  success. Valid matched partitions still count. `all_errors` does not
  imply all records were lost. `acks=0` is `no_ack_required`, never success.
- `exchange_summary.batches` holds attempt lists in send order.
  `first_acknowledged_attempt` is the earliest **send** with a positive
  result, not the first reply by wall time. `acknowledged_on_retry`
  counts batches confirmed only on a subsequent attempt.
  `acknowledged_records` counts each linked, acknowledged batch once,
  not distinct payloads, committed transactions or consumed records.

| Exit | Meaning |
| --- | --- |
| 0 | Observed, including broker errors and sends requiring no reply. |
| 3 | Gaps, a count mismatch or no requests. Read stdout. Try the [collision](fixtures/kafka-evidence-collision-synthetic.json) and [incomplete](fixtures/kafka-evidence-gaps-synthetic.json) examples. |
| 2 | Invalid input. No partial stdout. JSON stderr uses `evidence_kafka_options_invalid`, `evidence_kafka_read_failed` or `evidence_kafka_report_invalid`. |

One regular, non-symlink UTF-8 JSON file, at most 2 MiB, 64 connections,
256 events per connection and 64 unique topic-partition keys per event.
Omit unknown optional fields rather than writing null. Do not supply
message bodies, keys, topic names, client IDs, credentials or error text.
The [prepared Kafka shelf](book/reference-kafka-surface.md) still recognizes
only packet prefixes. It cannot generate these observations.

Protocol references: [Kafka protocol and error table](https://kafka.apache.org/44/design/protocol/),
[producer acknowledgement settings](https://kafka.apache.org/44/configuration/producer-configs/)
and [Produce response schema](https://github.com/apache/kafka/blob/trunk/clients/src/main/resources/common/message/ProduceResponse.json).
Rust API: `gewyvern::evidence::kafka::diagnose(&str)`.
See [reader tests](../tests/kafka_evidence_tdd.rs),
[CLI contract](../tests/machine_error_contract_tdd/kafka_evidence.rs)
and [saved-reader measurements](performance-baselines.md#saved-kafka-produce-reader).

## Maintaining the produce rules

[produce.gewy](../src/evidence/kafka/produce.gewy) defines the offline decisions.
Missing partitions take precedence over an apparently unanimous result.
The policy distinguishes no-ack requests, timeouts, collisions and mixed
partition outcomes. Batch lineage, late replies, offsets and the actual
number of acknowledged records stay in the [host](../src/evidence/kafka/exchange.rs).

Use `cargo dev check evidence kafka` to preflight the rules and
`cargo dev test evidence kafka` for the [Rust bindings](../src/evidence/kafka/policy.rs).
Run `cargo test --locked --offline --profile lean -p gewyvern --test kafka_evidence_tdd`
for the product path. Neither the report nor the CLI can replace the policy at runtime.
