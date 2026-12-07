# Reference: mDNS Surface

Read this page after the generic protocol surface when the runtime path looks
like local-link multicast name discovery rather than a generic UDP datagram.

Use it for:

- `mdns` family lookup
- default entry selection for `query`
- response and probe entry selection when the local-link discovery direction is
  already known
- keeping multicast discovery lookups separate from unicast DNS pages

Current canonical entries:

- [`query`](reference-mdns-query-surface.md) as the default entry
- [`response`](reference-mdns-response-surface.md) with entry aliases
  `answer`, `announcement`, `mdns-response`, and `mdns_response`
- [`probe`](reference-mdns-probe-surface.md) with entry aliases
  `claim`, `conflict-check`, `mdns-probe`, and `mdns_probe`

Default entry: `query`

The current line treats mDNS as a compact local-link discovery cluster:

- `query` for active multicast name lookup
- `response` for answer or announcement traffic
- `probe` for name-conflict probing before claiming or advertising a name

Operator rule:

- `query` requires an outbound query-shaped datagram. A response seen on its
  own can appear as a stage, but does not qualify query IR.
- `response` requires an inbound response-shaped datagram. This does not tell
  a solicited reply from an unsolicited announcement.
- `probe` accepts outbound query headers declaring 1 question / 1 authority
  record or 3 questions / 4 authority records. An ordinary lookup without
  authority records does not
  qualify. This tests a header shape, not ownership of a name.

All three entries require both UDP ports to be 5353 and the observed ID to be
zero. They do not verify multicast destination, decode names or records, or
correlate replies. The [Linux Avahi check](../live-mdns.md) qualifies a
single-host IPv4 link; the [capability map](../protocol-capability-map.md)
lists prepared-input and real-peer evidence separately.

Read in this order:

1. [docs/book/reference-protocol-surface.md](reference-protocol-surface.md)
2. [docs/book/reference-mdns-surface.md](reference-mdns-surface.md)
3. one mDNS subpage:
   [docs/book/reference-mdns-query-surface.md](reference-mdns-query-surface.md),
   [docs/book/reference-mdns-response-surface.md](reference-mdns-response-surface.md),
   or [docs/book/reference-mdns-probe-surface.md](reference-mdns-probe-surface.md)
4. [docs/book/reference-ir-lowering.md](reference-ir-lowering.md)
