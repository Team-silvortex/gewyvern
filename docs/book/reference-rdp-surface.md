# Reference: RDP Protocol Surface

Use this page when Remote Desktop traffic should be treated as a remote-access
session instead of a generic TCP/3389 flow.

Default entry: `connect`

Protocol aliases: `desktop-channel`, `desktop-connect`, `rdp-channel`,
`desktop-denied`, `negotiation-failed`, `negotiation_failure`, `rdp-channel`,
`rdp-connect`, `rdp-data`, `rdp-denied`, `rdp-failed`, `x224-connect`,
`x224-disconnect`

Read this alongside:

- [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
- one narrower RDP subpage
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## What This Shelf Covers

The current RDP family models:

- TPKT/X.224 connection establishment
- data TPDU channel traffic after setup
- X.224 disconnect and negotiation failure signals

The [offline predicates](../dsl-reference.md#rdp-smb-and-s3-observations)
match an X.224 request and first reply by client reference or two directions
of MCS data by channel ID. A failure inside a confirm is not a successful
confirmation. No login, desktop interaction or live capture is established.

## RDP Surface Map

### Connect

- [docs/book/reference-rdp-connect-surface.md](docs/book/reference-rdp-connect-surface.md)
  X.224 connection request and confirmation.

Typical entries:

- `connect`

### Channel

- [docs/book/reference-rdp-channel-surface.md](docs/book/reference-rdp-channel-surface.md)
  Data TPDU channel traffic.

Typical entries:

- `channel`

### Denied

- [docs/book/reference-rdp-denied-surface.md](docs/book/reference-rdp-denied-surface.md)
  X.224 disconnect and negotiation failure traffic.

Typical entries:

- `denied`
