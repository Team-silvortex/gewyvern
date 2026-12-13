# Reference: Loki Ruler Surface

The Loki ruler surface tracks API requests that inspect or mutate log-derived
recording and alerting rules.

Family hub: [Loki surface](docs/book/reference-loki-surface.md)

Canonical entries: `rules`

## Debugging Focus

- Rule reads support the collection, namespace or group path.
- A POST candidate requires a namespace. It does not prove persistence.

## Typical Question

Use this surface when logs are queryable but log-derived alerts or recording
rules do not behave as expected.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `loki-ruler`
- `loki-rules`
- `loki_rules`
- `rule`
- `rule-groups`
- `rule_groups`
- `ruler`

<!-- gewyvern:entry-aliases:end -->
