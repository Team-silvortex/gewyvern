# Reference: Jaeger Protocol Surface

Use this page when trace traffic should be interpreted as Jaeger ingest, agent,
query, sampling, or dependency-map intent rather than only generic HTTP, gRPC,
or UDP traffic.

Default entry: `collector`

Protocol aliases: `jaeger`, `jaeger-collector`, `jaeger_collector`,
`trace-collector`, `jaeger-agent`, `jaeger-agent-thrift`, `jaeger_agent`,
`jaeger_agent_thrift`, `jaeger-query`, `jaeger_query`, `trace-query`,
`jaeger-sampling`, `jaeger_sampling`, `sampling-strategy`,
`jaeger-dependencies`, `jaeger_dependencies`, `service-dependencies`

## What This Shelf Covers

The [offline checks](../protocol-capability-map.md#operations-on-shared-endpoints)
cover selected [Jaeger HTTP routes](https://www.jaegertracing.io/docs/1.76/architecture/apis/)
and a compact [Thrift agent](https://github.com/jaegertracing/jaeger-idl/blob/main/thrift/agent.thrift)
header. HTTP entries also recognize port 80 except for the legacy `/sampling` path.

- `collector`: POST `/api/traces` on TCP 14268.
- `agent-thrift`: outbound UDP 6831, compact Thrift v1 oneway, one-byte
  sequence ID, length-prefixed `emitBatch` and the first struct field marker.
- `query`: GET `/api/traces` or `/api/traces/{id}` on TCP 16686.
- `sampling`: GET `/api/sampling` on TCP 14268 or `/sampling` on TCP 5778.
- `dependencies`: GET `/api/dependencies` on TCP 16686.

These candidates do not validate trace IDs, decode spans, correlate responses
or prove storage. Native gRPC and binary Thrift are outside this fixture.

## Jaeger Surface Map

### Trace Ingest

- [docs/book/reference-jaeger-trace-ingest-surface.md](docs/book/reference-jaeger-trace-ingest-surface.md)
  Collector and agent span ingress.

Typical entries:

- `collector`
- `agent-thrift`

### Trace Query And Dependencies

- [docs/book/reference-jaeger-trace-read-surface.md](docs/book/reference-jaeger-trace-read-surface.md)
  Trace query and service dependency reads.

Typical entries:

- `query`
- `dependencies`

### Sampling Control

- [docs/book/reference-jaeger-sampling-surface.md](docs/book/reference-jaeger-sampling-surface.md)
  Sampling strategy requests.

Typical entries:

- `sampling`

## Reading Order

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-jaeger-surface.md](docs/book/reference-jaeger-surface.md)
3. one narrower Jaeger subpage
4. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
