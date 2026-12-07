# Reference: DHCP Lease Surface

Read this page when the path is clearly in lease acquisition or renewal.

Canonical entries covered here:

- `discover`
- `nak`
- `request`

Current accepted aliases:

- `offer-probe`
- `lease-discover`
- `offer-denied`
- `lease-denied`
- `lease-request`
- `renew`

Operational split:

- `discover` looks for DISCOVER and OFFER message types
- `nak` looks for a REQUEST and a negative acknowledgement
- `request` distinguishes an ACK from an OFFER; an ACK alone does not prove a lease was installed

These entries read prepared packet facts. They check the client/server ports,
direction and BOOTP opcode, the four-byte DHCP cookie at payload offset 236,
and a leading [message type option (53, length 1)](https://www.rfc-editor.org/rfc/rfc2132#section-9.6).
They do not search later options or correlate transaction IDs. An unrelated
option with an ACK-like value at byte 242 is not an ACK.

The [Linux UDP collector](../live-udp-capture.md) exports at most the first
128 payload bytes. It cannot supply these lease signatures. A missing stage
on such input is **not** evidence of timeout, refusal or packet loss. The
default `client` entry observes broader BOOTP request/reply directions; its
phase labels do not establish which DHCP message types were exchanged.

Protocol package aliases also remain accepted:

- `dhcp-discover`
- `dhcp_discover`
- `dhcp-request`
- `dhcp_request`
- `dhcp-nak`
- `dhcp_nak`

Return to the family hub:

- [docs/book/reference-dhcp-surface.md](docs/book/reference-dhcp-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `dhcp-discover`
- `dhcp-nak`
- `dhcp-request`
- `dhcp_discover`
- `dhcp_nak`
- `dhcp_request`
- `lease-denied`
- `lease-discover`
- `lease-request`
- `offer-denied`
- `offer-probe`
- `renew`

<!-- gewyvern:entry-aliases:end -->
