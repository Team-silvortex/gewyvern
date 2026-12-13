# Reference: GraphQL Query Surface

The `graphql/query` entry tracks read-style GraphQL traffic over HTTP GET or POST.

Family hub: [GraphQL surface](docs/book/reference-graphql-surface.md)

Canonical entry: `query`

## Debugging Focus

- GET requires a `query` parameter with a query or shorthand selection.
- A JSON POST must contain that operation in the top-level `query` field.
- A word in a variable, a bare method or an HTTP reply is insufficient.

## Typical Question

Use this entry when reads fail, stall, or route through the wrong proxy or gateway.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `fetch`
- `gql`
- `gql-query`
- `gql_query`
- `graphql-query`
- `graphql_query`
- `lookup`
- `read`

<!-- gewyvern:entry-aliases:end -->
