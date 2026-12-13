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
