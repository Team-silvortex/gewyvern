# Reference: ICMP Echo Surface

Read this page when the selected ICMP entry is `echo`.

This surface is for classic reachability probes:

- an outbound ICMP echo request, type `8`
- an inbound ICMP echo reply, type `0`

Canonical entry:

- `echo`

Entry aliases:

- `echo-request`
- `echo-reply`
- `ping-check`

Package aliases:

- `icmp-echo`
- `icmp_echo`
- `ping`

Operator interpretation:

- `send_echo_request` and `receive_echo_reply` each require a complete
  eight-byte Echo header with code zero.
- Only an ordered pair with matching identifier and sequence on the same
  socket qualifies for IR. A single stage is not evidence of a failed probe
  or a delivered payload.

See the [offline evidence limits](../protocol-capability-map.md#link-and-icmp-evidence).

Read this alongside:

- [docs/book/reference-icmp-surface.md](docs/book/reference-icmp-surface.md)
- [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `echo-reply`
- `echo-request`
- `icmp-echo`
- `icmp_echo`
- `ping`
- `ping-check`

<!-- gewyvern:entry-aliases:end -->
