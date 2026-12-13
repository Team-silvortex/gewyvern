# Reference: Kerberos TGS Surface

Read this page when the path is clearly in the ticket-granting exchange rather
than initial login.

Canonical entries covered here:

- `tgs`

Current accepted aliases:

- `ticket`
- `service-ticket`

Operational split:

- `tgs` pairs TGS-REQ with TGS-REP on the same retained client socket.
  Only envelope structure is checked. Neither issuance nor usability of a
  particular ticket can be inferred.

Return to the family hub:

- [docs/book/reference-kerberos-surface.md](docs/book/reference-kerberos-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `service-ticket`
- `ticket`

<!-- gewyvern:entry-aliases:end -->
