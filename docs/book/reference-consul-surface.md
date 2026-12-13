# Reference: Consul Surface

The Consul fixtures distinguish selected plaintext HTTP/1 request paths on
TCP 8500 or 80. For example, the [health API](https://developer.hashicorp.com/consul/api-docs/health)
has both check lookups and service discovery queries.

Default entry: `service`

Protocol aliases: `consul-agent`, `consul-health`, `consul_health`, `consul-catalog`, `consul_catalog`, `consul-service`, `consul_service`, `service-discovery`, `consul-kv`, `consul_kv`, `consul-session`, `consul_session`

Navigation: [protocol surface](docs/book/reference-protocol-surface.md), [IR lowering](docs/book/reference-ir-lowering.md)

## Entries

- [`health`](docs/book/reference-consul-discovery-surface.md) matches `GET /v1/health/{checks,node,state}/{name}`.
- [`catalog`](docs/book/reference-consul-discovery-surface.md) matches GET under `/v1/catalog/` for `nodes`, `services`, `datacenters`, `node/{name}` or `service/{name}`.
- [`service`](docs/book/reference-consul-discovery-surface.md) matches GET on `/v1/health/service/{name}`, `/v1/agent/service/{id}` or `/v1/agent/services`.
- [`kv`](docs/book/reference-consul-state-surface.md) matches GET or PUT on `/v1/kv/` with one or more key segments.
- [`session`](docs/book/reference-consul-state-surface.md) matches PUT on `/v1/session/create`, `/v1/session/renew/{id}` or `/v1/session/destroy/{id}`.

## Operator Use

Start with `service` when callers resolve the wrong endpoint. Use `health` when
healthy instances disappear. Use `catalog` when inventory differs from agent
state. Use `kv` and `session` when lock ownership or lightweight coordination
state looks unstable.

## Limits

The [offline checks](../protocol-capability-map.md#http-api-request-evidence)
require a complete request line in the first 128 bytes of one packet. An
inbound `HTTP/` prefix is not a correlated response or a success signal.
These requests do not establish agent state, service availability, stored
values, ACL decisions, session lifetime or lock ownership.
