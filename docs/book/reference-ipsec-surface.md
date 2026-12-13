# Reference: IPsec Protocol Surface

Use this surface to distinguish native ESP and AH header candidates in
prepared IPv4 or IPv6 facts. IP protocol numbers alone are insufficient.

Read this alongside:

- [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
- [docs/book/reference-ipsec-security-surface.md](docs/book/reference-ipsec-security-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

## Entries

Default entry: `esp`.

| Entry | Focus | Typical Signal |
| --- | --- | --- |
| `esp` | IP protocol 50 | Fixed SPI and sequence header with aligned trailer space |
| `ah` | IP protocol 51 | Fixed header, zero reserved field and compatible AH length |

## Operator Notes

A single qualifying packet in either direction is enough. These entries
do not validate cryptography, identify the security association or cover
UDP encapsulation. See [offline evidence](../protocol-capability-map.md#security-and-proxy-evidence).

## Aliases

- `esp`: `esp`, `ipsec-esp`, `ipsec_esp`, `secure-encapsulation`
- `ah`: `ah`, `ipsec-ah`, `ipsec_ah`, `auth-header`, `authenticated-header`

