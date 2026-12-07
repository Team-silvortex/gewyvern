# Reference: mDNS Probe Surface

This shelf covers mDNS probing before a host claims or advertises a local name.

Read this alongside:

- [docs/book/reference-mdns-surface.md](reference-mdns-surface.md)
- [docs/book/reference-protocol-family-shelves.md](reference-protocol-family-shelves.md)
- [docs/book/reference-ir-lowering.md](reference-ir-lowering.md)

## Shelf

- key: `probe`
- label: `Probe`
- entries: `probe`

## Entry

### `probe`

Accepted entry aliases include `claim`, `conflict-check`, `mdns-probe`, and
`mdns_probe`.

Use `probe` when the important first question is:

- “is this host checking for local name conflicts before claiming a name?”
- “did a probe leave without a useful local-link answer?”
- “should name-conflict handling be inspected before blaming DNS resolution?”

The runtime phase is:

- `send_probe`

Zero flags alone are not evidence of probing. The supported candidate is
outbound UDP 5353 to 5353, with zero ID and flags, an observed final header
byte, and declared question/authority counts of **1/1** (fixture) or **3/4**
([real Avahi startup](../live-mdns.md)). Ordinary queries with no authority
records, incomplete captured headers and other count combinations do not
produce this stage. The matcher does not inspect the proposed record or
prove a conflict or successful name registration. For the role of the
authority section, see [RFC 6762, Section 8.2](https://www.rfc-editor.org/rfc/rfc6762.html#section-8.2).


<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `claim`
- `conflict-check`
- `mdns-probe`
- `mdns_probe`

<!-- gewyvern:entry-aliases:end -->
