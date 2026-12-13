# Reference: Hysteria2 Relay Surface

Read this page when the path is clearly HY2 relay traffic rather than auth
setup.

Canonical entries covered here:

- `udp`
- `tcp`

Current accepted aliases:

- `hy2-udp`
- `hy2-relay`
- `hysteria2-udp`
- `hy2-tcp`
- `hy2-stream`
- `hysteria2-tcp`

Operational split:

- `udp` requires UDP enabled and two unfragmented datagrams in opposite directions sharing one session ID. This is not a message acknowledgment.
- `tcp` requires paired request and status-zero response headers on a separate client stream.
- Both require prior HY2 request and 233 evidence on this connection. Neither proves forwarding.

Return to the family hub:

- [docs/book/reference-hy2-surface.md](docs/book/reference-hy2-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `hy2-relay`
- `hy2-stream`
- `hy2-tcp`
- `hy2-udp`
- `hysteria2-tcp`
- `hysteria2-udp`

<!-- gewyvern:entry-aliases:end -->
