# Reference: GraphQL Mutation Surface

The `graphql/mutation` entry tracks write-style GraphQL traffic over HTTP POST.

Family hub: [GraphQL surface](docs/book/reference-graphql-surface.md)

Canonical entry: `mutation`

## Debugging Focus

- A complete JSON POST must declare `mutation` in the top-level `query` field.
- A query and a mutation may use the same endpoint. Neither proves success.

## Typical Question

Use this entry when reads work but writes fail, time out, or trigger policy gates.

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `change`
- `command`
- `gql-mutation`
- `gql_mutation`
- `graphql-mutation`
- `graphql_mutation`
- `write`

<!-- gewyvern:entry-aliases:end -->
