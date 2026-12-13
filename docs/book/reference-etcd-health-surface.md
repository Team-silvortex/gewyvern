# Reference: etcd Health Surface

Navigation: [etcd surface](docs/book/reference-etcd-surface.md), [protocol surface](docs/book/reference-protocol-surface.md)

This shelf covers the `health` entry for etcd.

Use this entry to check whether the client sent a probe. Missing request
evidence is not a failed health check.

## Entries

- `health`

## Signals

- `GET /health` or `POST /v3/maintenance/status` over plaintext HTTP/1 on TCP 2379.
- Neither request proves health. This entry does not decode replies, HTTP/2 or gRPC.

## Operator Notes

Treat health as the trust gate for the rest of the family. If a member cannot
answer health or status consistently, prefer topology and route checks before
debugging individual KV operations.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `cluster-health`
- `cluster_health`
- `etcd-health`
- `etcd-status`
- `etcd_health`
- `etcd_status`
- `healthcheck`
- `status`

<!-- gewyvern:entry-aliases:end -->
