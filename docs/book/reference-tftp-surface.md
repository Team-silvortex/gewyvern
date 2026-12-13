# Reference: TFTP Surface

Read this page after the generic protocol surface when the runtime looks like
Trivial File Transfer Protocol traffic over UDP.

Use it for:

- `tftp` family lookup
- default entry selection for `read`
- RRQ download paths that receive DATA
- WRQ upload paths that receive ACK
- explicit transfer failure paths that receive ERROR opcode 5
- protocol alias spellings such as `tftp-read`, `tftp_read`, `tftp-rrq`, `tftp_rrq`, `tftp-write`, `tftp_write`, `tftp-wrq`, `tftp_wrq`, `tftp-error`, and `tftp_error`
- entry alias spellings such as `rrq`, `wrq`, `download`, `upload`, `get`, `put`, `transfer-error`, `failed-transfer`, and `error-packet`
- lightweight boot, provisioning, firmware, or config-transfer debugging

Current canonical entries:

- `read` as the default entry
- `write`
- `error`

Default entry: `read`

Operator notes:

- Requests use UDP/69, with a nonempty name and terminated octet or
  netascii mode. The initial reply can use a different server port.
- `read` requires RRQ and DATA block 1, including a zero-length final
  block. `write` requires WRQ and ACK block 0.
- `error` covers RRQ followed by a base ERROR with a terminated message.
  An ERROR alone does not identify the request.
- The same client socket and local port are required. Multiple pending
  requests with the same key are ambiguous. There is no peer IP binding,
  option negotiation, later block tracking or file completion verdict.

See the [offline evidence limits](../protocol-capability-map.md#udp-message-evidence).

Read in this order:

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-tftp-surface.md](docs/book/reference-tftp-surface.md)
3. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
