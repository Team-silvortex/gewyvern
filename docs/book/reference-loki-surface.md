# Reference: Loki Protocol Surface

Use this page when log traffic should be interpreted as Loki ingest, query,
tail, metadata, or ruler intent rather than only generic HTTP traffic.

Default entry: `push`

Protocol aliases: `loki`, `loki-push`, `loki_push`, `log-push`,
`logs-push`, `loki-query`, `loki_query`, `logql`, `loki-range-query`,
`loki-tail`, `loki_tail`, `log-tail`, `loki-labels`, `loki_labels`,
`loki-series`, `loki-rules`, `loki_rules`, `loki-ruler`

## What This Shelf Covers

The [offline checks](../protocol-capability-map.md#operations-on-shared-endpoints)
match plaintext HTTP/1 requests on TCP 3100 or 80. Under `/loki/api/v1/`
the following paths are recognized:

- `push`: POST `push`.
- `query`: GET or POST attempts on `query` or `query_range`.
- `tail`: GET `tail`, not a successful upgrade or frame.
- `labels`: GET `labels`, `label/{name}/values` or `series`.
- `rules`: GET `rules`, `rules/{namespace}` or `rules/{namespace}/{group}`; POST `rules/{namespace}`.

A matching request does not establish that the [Loki API](https://grafana.com/docs/loki/latest/reference/loki-http-api/)
accepts the method or that results arrived. No LogQL or compressed payload
is decoded.

## Loki Surface Map

### Log Ingest

- [docs/book/reference-loki-log-ingest-surface.md](docs/book/reference-loki-log-ingest-surface.md)
  Log push and write response posture.

Typical entries:

- `push`

### Log Query And Metadata

- [docs/book/reference-loki-log-read-surface.md](docs/book/reference-loki-log-read-surface.md)
  Query, live tail, label, and series metadata traffic.

Typical entries:

- `query`
- `tail`
- `labels`

### Ruler

- [docs/book/reference-loki-ruler-surface.md](docs/book/reference-loki-ruler-surface.md)
  Loki ruler API reads and mutations.

Typical entries:

- `rules`

## Reading Order

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-loki-surface.md](docs/book/reference-loki-surface.md)
3. one narrower Loki subpage
4. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
