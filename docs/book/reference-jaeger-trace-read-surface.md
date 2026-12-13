# Reference: Jaeger Trace Read Surface

The Jaeger trace-read surface tracks query API and dependency graph reads.

Family hub: [Jaeger surface](docs/book/reference-jaeger-surface.md)

Canonical entries: `query`, `dependencies`

## Debugging Focus

- Trace queries use GET, unlike collector POST on the same `/api/traces` path.
- GET `/api/dependencies` is a separate request. No response content is decoded.

## Typical Question

Use this surface when traces were ingested but search, trace detail, or service
dependency views do not show the expected data.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `dependencies`
- `dependency-graph`
- `jaeger-dependencies`
- `jaeger-query`
- `jaeger_dependencies`
- `jaeger_query`
- `service-dependencies`
- `service-graph`
- `service_graph`
- `trace`
- `trace-query`
- `trace-search`
- `trace_search`
- `traces`

<!-- gewyvern:entry-aliases:end -->
