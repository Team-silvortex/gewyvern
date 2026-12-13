# Reference: Hysteria2 Auth Surface

Read this page when the path is clearly HY2 authentication posture rather than
relay forwarding.

Canonical entries covered here:

- `auth`

Current accepted aliases:

- `hy2-auth`
- `hysteria2-auth`
- `hysteria2`

Operational split:

- `auth` requires a redacted POST /auth for authority hysteria and an HTTP/3 status 233 with a UDP capability flag on the same stream. It does not validate credentials or identity.
- move to the relay subpage once the path is carrying payload traffic

Return to the family hub:

- [docs/book/reference-hy2-surface.md](docs/book/reference-hy2-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `hy2-auth`
- `hysteria2`
- `hysteria2-auth`

<!-- gewyvern:entry-aliases:end -->
