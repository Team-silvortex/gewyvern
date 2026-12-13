# Reference: SSDP Surface

Read this page after the generic protocol surface when the runtime path looks
like local service discovery traffic rather than an arbitrary UDP exchange.

Use it for:

- `ssdp` family lookup
- default entry selection for `discovery`
- `notify` entry selection for device advertisements
- keeping device and service advertisement discovery distinct from HTTP control

Current canonical entries:

- [`discovery`](docs/book/reference-ssdp-discovery-surface.md) as the default
  entry
- [`notify`](docs/book/reference-ssdp-notify-surface.md) with entry aliases
  `advertise`, `alive`, `byebye`, `ssdp-notify`, and `ssdp_notify`

Default entry: `discovery`

The [offline examples](../protocol-capability-map.md#udp-message-evidence)
use synthetic datagrams with complete header blocks. No discovery
traffic is generated. Choose `discovery` for a search and its compatible
response or `notify` for an outbound advertisement. Neither identifies
a real device or establishes availability.

Read in this order:

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-ssdp-surface.md](docs/book/reference-ssdp-surface.md)
3. one SSDP subpage:
   [docs/book/reference-ssdp-discovery-surface.md](docs/book/reference-ssdp-discovery-surface.md)
   or [docs/book/reference-ssdp-notify-surface.md](docs/book/reference-ssdp-notify-surface.md)
4. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
