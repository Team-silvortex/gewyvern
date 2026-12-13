# Reference: L2TP Protocol Surface

Use these entries to distinguish L2TPv2 control and session headers in
prepared UDP facts with port `1701` on either side.

Read this alongside:

- [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
- [docs/book/reference-l2tp-tunnel-surface.md](docs/book/reference-l2tp-tunnel-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Entries

Default entry: `control`.

| Entry | Focus | Typical Signal |
| --- | --- | --- |
| `control` | L2TPv2 control | Length, sequence fields and leading Message Type AVP |
| `session` | L2TPv2 data | Nonzero IDs and a PPP protocol field after optional header fields |

## Operator Notes

A control flag alone does not identify a message. A session header does
not establish that negotiation succeeded, and the rules do not decrypt
IPsec. See the [offline evidence limits](../protocol-capability-map.md#tunnel-session-evidence).

## Aliases

- `control`: `l2tp-control`, `l2tp_control`, `l2tp-tunnel`, `l2tp_tunnel`
- `session`: `l2tp-session`, `l2tp_session`, `l2tp-data`, `l2tp_data`
