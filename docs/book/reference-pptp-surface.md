# Reference: PPTP Protocol Surface

Use the two entries independently on prepared facts. A TCP control header
and an Enhanced GRE data header are different observations.

Read this alongside:

- [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
- [docs/book/reference-pptp-tunnel-surface.md](docs/book/reference-pptp-tunnel-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Entries

Default entry: `control`.

| Entry | Focus | Typical Signal |
| --- | --- | --- |
| `control` | TCP port `1723` on either side | Aligned control header with known type, matching length and cookie |
| `data` | Enhanced GREv1 | Protocol 0x880b, Call ID, sequence, payload length and PPP protocol field |

## Operator Notes

- Neither a TCP connection nor the magic cookie alone qualifies.
- Ordinary GREv0 and ACK-only frames do not qualify as PPTP data.
- No control/data pairing or delivery is inferred. See the
  [offline evidence limits](../protocol-capability-map.md#tunnel-session-evidence).

## Aliases

- `control`: `pptp-control`, `pptp_control`, `pptp-tunnel`, `pptp_tunnel`
- `data`: `pptp-data`, `pptp_data`, `pptp-gre`, `pptp_gre`
