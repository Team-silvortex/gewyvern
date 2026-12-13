# Reference: GRE Protocol Surface

GRE support gives gewyvern a first tunnel-oriented view over IP protocol 47
traffic. Use it when a packet path looks like raw encapsulation rather than a
normal TCP or UDP application session.

Read this alongside:

- [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
- [docs/book/reference-gre-tunnel-surface.md](docs/book/reference-gre-tunnel-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Entries

Default entry: `encap`.

| Entry | Focus | Typical Signal |
| --- | --- | --- |
| `encap` | GREv0 data on IP protocol 47 | Supported inner header after all indicated optional words |
| `keepalive` | Empty GRE protocol-type-zero candidate | Bare four-byte return or 28-byte GRE/IPv4 wrapper |

## Operator Notes

- A zero flags/version word is common in data traffic. It does not prove a
  keepalive. A wrapped probe can also satisfy the outer encapsulation entry.
- The data entry accounts for checksum, key and sequence words and checks
  the next Ethernet II, IPv4 or IPv6 header. It does not validate checksums.
- A candidate in one direction does not establish a matching reply or
  working tunnel. See the [offline evidence limits](../protocol-capability-map.md#tunnel-header-evidence).

## Aliases

- `encap`: `encapsulation`, `gre-tunnel`, `gre_tunnel`, `tunnel`
- `keepalive`: `gre-keepalive`, `gre_keepalive`, `keep-alive`, `tunnel-keepalive`
