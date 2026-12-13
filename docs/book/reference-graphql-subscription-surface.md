# Reference: GraphQL Subscription Surface

The `graphql/subscription` entry identifies an HTTP subscription declaration.

Family hub: [GraphQL surface](docs/book/reference-graphql-surface.md)

Canonical entry: `subscription`

## Debugging Focus

- The JSON document must declare a simple `subscription` operation.
- An HTTP upgrade, a 101 status or a WebSocket text frame alone does not qualify.
- Event delivery requires independent evidence.

## Typical Question

Did the client request a subscription, or did it only open a connection?

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `gql-subscription`
- `gql_subscription`
- `graphql-subscription`
- `graphql_subscription`
- `live`
- `stream`
- `subscribe`

<!-- gewyvern:entry-aliases:end -->
