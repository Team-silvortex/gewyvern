# Reference: GraphQL Surface

The [offline checks](../protocol-capability-map.md#operations-on-shared-endpoints)
classify simple HTTP/1 request documents on `/graphql` (TCP 80 or 4000).
They do not inspect WebSocket frames.

Default entry: `query`

Protocol aliases: `gql`, `graphql-query`, `graphql_query`, `gql-query`, `gql_query`, `graphql-mutation`, `graphql_mutation`, `gql-mutation`, `gql_mutation`, `graphql-subscription`, `graphql_subscription`, `gql-subscription`, `gql_subscription`

Navigation: [protocol surface](docs/book/reference-protocol-surface.md), [IR lowering](docs/book/reference-ir-lowering.md)

## Entries

- [`query`](docs/book/reference-graphql-query-surface.md) tracks read-style GraphQL request paths over HTTP GET or POST.
- [`mutation`](docs/book/reference-graphql-mutation-surface.md) tracks write-style GraphQL request paths over HTTP POST.
- [`subscription`](docs/book/reference-graphql-subscription-surface.md) matches an explicit subscription in a JSON POST, not a live stream.

## Operator Use

Start with `query` for read failures and general endpoint reachability. Move to `mutation` when the failure is write-specific. Use `subscription` when the issue only appears in live updates or event streams.

## Limits

The [request predicate](../dsl-reference.md) requires an aligned HTTP/1
line within 128 bytes. GET checks the `query` parameter. POST requires a
complete length-delimited JSON request within 256 bytes. A nonempty
`operationName` must match the single declaration. The matcher skips
complex documents rather than inferring intent from the method. This
is a subset of [GraphQL over HTTP](https://github.com/graphql/graphql-over-http/blob/main/spec/GraphQLOverHTTP.md),
not schema validation or proof of execution.
