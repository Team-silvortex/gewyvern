# Reference: GENEVE Protocol Surface

GENEVE support gives gewyvern a UDP overlay view for extensible virtual network
traffic carried on port `6081`. Use it when option metadata may be as important
as the encapsulated payload.

Read this alongside:

- [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
- [docs/book/reference-geneve-overlay-surface.md](docs/book/reference-geneve-overlay-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

VXLAN is the neighboring overlay family to compare against when option metadata
is not part of the packet shape.

## Entries

Default entry: `encap`.

| Entry | Focus | Typical Signal |
| --- | --- | --- |
| `encap` | Geneve v0 data | UDP destination 6081 and a supported inner header after all options |
| `options` | Geneve v0 data with options | Same checks plus a nonempty option list |

## Operator Notes

- Check the destination port, not the source. Control messages and extended
  layouts are outside this data-only subset.
- The total option length and each option data length count four-byte
  units. Each option has an additional four-byte header. A zero-length value
  still has a header and counts as an option.
- Missing bytes do not prove there are no options. See the
  [offline evidence limits](../protocol-capability-map.md#tunnel-header-evidence).

## Aliases

- `encap`: `geneve-tunnel`, `geneve_tunnel`, `overlay-options`, `geneve-overlay`
- `options`: `geneve-options`, `geneve_options`, `geneve-tlv`, `geneve_tlv`, `optioned-overlay`
