# Reference: VXLAN Protocol Surface

VXLAN support gives gewyvern a UDP overlay view for virtual L2 traffic carried
on port `4789`. Use it when the first debugging question is whether a tenant
overlay is present before following the inner Ethernet payload.

Read this alongside:

- [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
- [docs/book/reference-vxlan-overlay-surface.md](docs/book/reference-vxlan-overlay-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

GRE is still useful context when debugging encapsulated payload movement, but
VXLAN keeps its own overlay surface.

## Entries

Default entry: `encap`.

| Entry | Focus | Typical Signal |
| --- | --- | --- |
| `encap` | Classic VXLAN data | UDP destination 4789 with VXLAN and inner Ethernet II headers |
| `vni` | VNI field present | Same header checks, with VNI-specific stage names |

## Operator Notes

- Both entries require the I flag, a complete three-byte VNI and the
  inner Ethernet II header. They describe the same classic VXLAN format.
- A random source port is normal. The destination is the local port on
  ingress and the remote port on egress.
- The [offline evidence](../protocol-capability-map.md#tunnel-header-evidence)
  does not establish tenant identity or successful forwarding.

## Aliases

- `encap`: `vxlan-tunnel`, `vxlan_tunnel`, `overlay`, `vni-overlay`
- `vni`: `vxlan-vni`, `vxlan_vni`, `vni`, `tenant-overlay`
