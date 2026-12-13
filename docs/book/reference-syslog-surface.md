# Reference: Syslog Surface

Read this page after the generic protocol surface when the runtime looks like
classic syslog forwarding, relay, or secure syslog transport setup.

Use it for:

- `syslog` family lookup
- default entry selection for `udp`
- UDP syslog datagrams sent to port 514
- TCP syslog streams sent to port 514
- TLS ClientHello header candidate on port 6514
- protocol aliases such as `syslog-udp`, `syslog_udp`, `syslog-tcp`,
  `syslog_tcp`, `syslog-tls`, `syslog_tls`, and `syslog-secure`
- entry aliases such as `datagram`, `message`, `rfc3164`, `rfc5424`, `stream`, `octet-counted`, `secure`, and `rfc5425`

Current canonical entries:

- `udp` as the default entry
- `tcp`
- `tls`

Default entry: `udp`

Operator notes:

- [Live UDP/514](../live-syslog.md) counts matching outbound headers by
  format and severity. Partial prefixes are reported separately. Use
  `--summary-only` to avoid exporting the raw log prefix.
- [Offline classification](../dsl-reference.md#imap-sip-and-syslog-observations)
  requires PRI 0 to 191 and a version 1 or classic BSD header. A leading
  angle bracket or port alone is insufficient.
- TCP requires a single octet-counted or LF/CRLF-delimited frame.
  No severity extraction, delivery acknowledgment or reassembly.
- On TCP/6514 a ClientHello-shaped header is transport evidence only.
  It does not prove a completed handshake or any encrypted log content.

Read in this order:

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-syslog-surface.md](docs/book/reference-syslog-surface.md)
3. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
