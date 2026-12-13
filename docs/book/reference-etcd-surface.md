# Reference: etcd Surface

The etcd fixtures recognize plaintext HTTP/1 requests on TCP 2379, including
selected [v3 gateway routes](https://github.com/etcd-io/etcd/blob/main/api/etcdserverpb/rpc.proto).
They do not identify native gRPC calls or encrypted traffic.

Default entry: `range`

Protocol aliases: `etcdctl`, `etcd-kv`, `etcd_kv`, `etcd-health`, `etcd_health`, `etcd-status`, `etcd_status`, `etcd-range`, `etcd_range`, `etcd-put`, `etcd_put`, `etcd-watch`, `etcd_watch`, `etcd-lease`, `etcd_lease`

Navigation: [protocol surface](docs/book/reference-protocol-surface.md), [IR lowering](docs/book/reference-ir-lowering.md)

## Entries

- [`health`](docs/book/reference-etcd-health-surface.md) matches `GET /health` or `POST /v3/maintenance/status`.
- [`range`](docs/book/reference-etcd-kv-surface.md) matches `POST /v3/kv/range`.
- [`put`](docs/book/reference-etcd-kv-surface.md) matches `POST /v3/kv/put`.
- [`watch`](docs/book/reference-etcd-stream-lifecycle-surface.md) matches `POST /v3/watch`, not event delivery.
- [`lease`](docs/book/reference-etcd-stream-lifecycle-surface.md) matches `POST /v3/lease/` followed by `grant`, `revoke`, `keepalive` or `timetolive`.

## Operator Use

Start with `health` when member reachability is unclear. Use `range` for stale
reads, revision confusion, or prefix-scan surprises. Use `watch` when consumers
miss updates or get cancelled after compaction. Use `lease` when keys disappear,
TTL refreshes stop, or service discovery liveness looks unstable.

## Limits

The [offline checks](../protocol-capability-map.md#http-api-request-evidence)
require a complete request line in the first 128 bytes of one packet. An
inbound `HTTP/` prefix is not a correlated response or a success signal.
The request alone does not establish member health, revision, quorum, a
successful write, stream creation or lease renewal.
