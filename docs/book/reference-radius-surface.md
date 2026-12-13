# Reference: RADIUS Surface

Read this page after the generic protocol surface when the runtime path looks
like RADIUS access control rather than a generic UDP exchange.

Use it for:

- `radius` family lookup
- default entry selection for `access`
- accepted-path aliases such as `login`, `auth`, and `radius-access`
- challenge continuation paths such as `radius-challenge`, `otp`, and `mfa`
- explicit denial paths such as `radius-denied`, `reject`, and `access-denied`

## Family Aliases

The current registry also accepts these family-level spellings for RADIUS entry
selection:

- `radius-challenge`
- `radius-denied`
- `radius_challenge`
- `radius_denied`

Current canonical entries:

- `access` as the default entry
- `challenge`
- `denied`

Default entry: `access`

The [offline subset](../dsl-reference.md#kerberos-and-radius-observations)
uses synthetic UDP/1812 messages. A qualifying pair shares its Identifier
and socket. Reuse while outstanding is ambiguous. A Challenge ends the
current request, not necessarily the conversation. No server identity or
access decision is verified.

Run `gewyvern --protocol radius --entry access --summary-only --json` to
inspect the offline [linked rounds](../dsl-reference.md#following-transactions).
The demo includes two independent results and a three-round path.
`program_timing.replies.follow` shows two links and a longest path of
three rounds. Switching to `challenge` or `denied` preserves those links.

In [chain statistics](../export-format.md#chain-statistics), the linked
path ends in one Accept. The first round takes 50 ms, the next two take
10 ms each, and there are two 10 ms gaps. That gives 90 ms end to end,
including 20 ms of cumulative wait. The demo uses synthetic event times,
not measured server latency.

Compare the [strict chain example](../examples/radius-chain-limits.gewy)
using `gewyvern --dsl docs/examples/radius-chain-limits.gewy --summary-only --json`.
The same final Accept is retained. With 75 ms and two rounds configured,
the [policy](../export-format.md#chain-policy) reports one late chain and
one excess-round violation, both on that same chain.

For a separate check on completed chains, run
`gewyvern --dsl docs/examples/radius-chain-assertions.gewy --summary-only --json`.
The [assertion example](../examples/radius-chain-assertions.gewy) accepts
either a two-round Reject or a three-round Accept. The latter matches once,
at exactly the 90 ms total, 20 ms cumulative wait and 10 ms gap limits.

## RADIUS Surface Map

### Access

- [docs/book/reference-radius-access-surface.md](docs/book/reference-radius-access-surface.md)
  Matched `Access-Request` and `Access-Accept` headers.

Typical entries:

- `access`

### Challenge

- [docs/book/reference-radius-challenge-surface.md](docs/book/reference-radius-challenge-surface.md)
  Continuation branch for `Access-Challenge` responses.

Typical entries:

- `challenge`

### Denied

- [docs/book/reference-radius-denied-surface.md](docs/book/reference-radius-denied-surface.md)
  Explicit refusal branch for `Access-Reject` responses.

Typical entries:

- `denied`

Read in this order:

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-radius-surface.md](docs/book/reference-radius-surface.md)
3. one exact RADIUS subpage
4. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
