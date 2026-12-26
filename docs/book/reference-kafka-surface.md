# Reference: Kafka Protocol Surface

Use this page when Kafka broker traffic should be treated as a first-class
streaming surface instead of a generic TCP exchange.

Default entry: `metadata`

Protocol aliases: `api-versions`, `api_versions`, `broker-api-versions`,
`broker_api_versions`, `broker-metadata`, `broker-read`, `broker-write`,
`consume`, `kafka-api-versions`, `kafka-fetch`, `kafka-metadata`,
`kafka-produce`, `kafka_api_versions`, `kafka_fetch`, `kafka_metadata`,
`kafka_produce`, `produce`, `topic-metadata`, `topic-read`, `topic-write`

## What This Shelf Covers

The current Kafka family models four lightweight broker paths:

- metadata discovery against TCP port `9092`
- ApiVersions compatibility negotiation against TCP port `9092`
- produce requests that write records to broker topic partitions
- fetch requests that read records from broker topic partitions

The [offline checks](../protocol-capability-map.md#broker-and-coordination-evidence)
require both bytes of the outbound [request API key](https://kafka.apache.org/44/design/protocol/)
at offsets 4 and 5: Produce 0, Fetch 1, Metadata 3 or ApiVersions 18.
An inbound prefix reaching byte 7 is recorded as `receive_broker_data`.
It cannot identify the API or qualify an operation without an outbound
request. There is no length validation, correlation ID matching or outcome
decoding.

For already decoded Produce exchanges, use the separate
[offline Kafka reader](../kafka-evidence.md). It requires independent
request and response metadata. The packet prefixes above cannot supply it.

## Kafka Surface Map

### Metadata

- [docs/book/reference-kafka-metadata-surface.md](reference-kafka-metadata-surface.md)
  Broker and topic metadata lookup.

Typical entries:

- `metadata`
- `api-versions`

### Produce

- [docs/book/reference-kafka-produce-surface.md](reference-kafka-produce-surface.md)
  Produce request/response path for topic writes.

Typical entries:

- `produce`

### Fetch

- [docs/book/reference-kafka-fetch-surface.md](reference-kafka-fetch-surface.md)
  Fetch request/response path for topic reads.

Typical entries:

- `fetch`

## Reading Order

1. [docs/book/reference-protocol-surface.md](reference-protocol-surface.md)
2. [docs/book/reference-kafka-surface.md](reference-kafka-surface.md)
3. one narrower Kafka subpage
4. [docs/book/reference-ir-lowering.md](reference-ir-lowering.md)
