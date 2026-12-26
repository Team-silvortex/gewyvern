# Reference: OTLP Collector Response Surface

The OTLP collector-response surface tracks accepted-with-drops and rejected
export responses from a collector, gateway, or telemetry proxy.

Family hub: [OTLP surface](reference-otlp-surface.md)

Canonical entries: `partial-success`, `export-error`

## Debugging Focus

- HTTP 200 with a positive rejection count for the same exported signal.
- HTTP 4xx or 5xx after a matching request, not a diagnosis of quota or transport failure.
- Warning-only responses are not evidence of rejected telemetry.

## Typical Question

Use this surface when telemetry traffic reaches a collector but the backend
still misses data, or when exporters retry without a clear application error.

With saved request positions and decoded rejection counts, use
[OTLP evidence](../otlp-evidence.md) to separate warning-only responses,
partial rejection, explicit total rejection and failures of unknown size.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `collector-error`
- `dropped-items`
- `dropped_items`
- `error`
- `export-failed`
- `export_failed`
- `otel-error`
- `otel-partial`
- `otlp-error`
- `otlp-export-error`
- `otlp-partial-success`
- `otlp_export_error`
- `otlp_partial_success`
- `partial`
- `partial_success`

<!-- gewyvern:entry-aliases:end -->
