# Reference: Prometheus Protocol Surface

Use this page when metrics traffic should be interpreted as Prometheus scrape,
remote-write, query, or alerting intent rather than only generic HTTP traffic.

Default entry: `scrape`

Protocol aliases: `prometheus`, `prom`, `prom-scrape`,
`prometheus-scrape`, `metrics-scrape`, `prometheus-remote-write`,
`prom-remote-write`, `prometheus_remote_write`, `prom_remote_write`,
`prometheus-query`, `prom-query`, `promql`, `prometheus_query`,
`alertmanager`, `prometheus-alertmanager`, `prom-alertmanager`,
`prometheus-rules`, `prom-rules`, `prometheus-rule-eval`, `prom_rule_eval`

## What This Shelf Covers

The [offline checks](../protocol-capability-map.md#operations-on-shared-endpoints)
match a plaintext HTTP/1 method and path, not the server identity. Port 80 is
also accepted for every entry. See the [Prometheus HTTP API](https://prometheus.io/docs/prometheus/latest/querying/api/)
and [Alertmanager API](https://github.com/prometheus/alertmanager/blob/main/api/v2/openapi.yaml).

- `scrape`: GET `/metrics` on 9100 or 9090. This endpoint is not unique to Prometheus.
- `remote-write`: POST `/api/v1/write` on 9090.
- `query`: GET or POST `/api/v1/query` or `/api/v1/query_range` on 9090.
- `alertmanager`: POST `/api/v2/alerts` on 9093.
- `rule-eval`: GET `/api/v1/rules` or `/api/v1/alerts` on 9090.

An inbound `HTTP/` prefix is not a paired response. No PromQL, batch decoding,
rule evaluation or notification outcome is inferred.

## Prometheus Surface Map

### Metrics Collection

- [docs/book/reference-prometheus-metrics-collection-surface.md](docs/book/reference-prometheus-metrics-collection-surface.md)
  Scrape and remote-write data movement.

Typical entries:

- `scrape`
- `remote-write`

### Query API

- [docs/book/reference-prometheus-query-surface.md](docs/book/reference-prometheus-query-surface.md)
  Query and range-query API calls.

Typical entries:

- `query`

### Alerting

- [docs/book/reference-prometheus-alerting-surface.md](docs/book/reference-prometheus-alerting-surface.md)
  Alertmanager and rule evaluation posture.

Typical entries:

- `alertmanager`
- `rule-eval`

## Reading Order

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-prometheus-surface.md](docs/book/reference-prometheus-surface.md)
3. one narrower Prometheus subpage
4. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
