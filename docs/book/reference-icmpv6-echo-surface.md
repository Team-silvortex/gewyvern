# Reference: ICMPv6 Echo Surface

ICMPv6 echo models IPv6 ping-style reachability checks.

## Canonical Entry

- family: `icmpv6`
- entry: `echo`
- shelf key: `echo`
- DSL: [dsl/icmpv6_echo_path.gewy](dsl/icmpv6_echo_path.gewy)

## Aliases

- `echo-request`
- `echo-reply`
- `icmp-v6`
- `icmp6`
- `icmpv6-echo`
- `icmpv6_echo`
- `ping6`
- `ping6-check`

## Runtime Shape

- A route or process alone is not an Echo observation. The outbound type
  `128` request and inbound type `129` reply need eight-byte headers and code zero.
- Only an ordered pair on the same socket with matching identifier and
  sequence qualifies for IR. The echoed data and peer address are not checked.

See the [offline evidence limits](../protocol-capability-map.md#link-and-icmp-evidence).

## Related Pages

- [docs/book/reference-icmpv6-surface.md](docs/book/reference-icmpv6-surface.md)
- [docs/book/reference-icmpv6-failure-surface.md](docs/book/reference-icmpv6-failure-surface.md)
- [docs/book/reference-ndp-surface.md](docs/book/reference-ndp-surface.md)

<!-- gewyvern:entry-aliases:start -->
## Current Entry Aliases

This generated block tracks the aliases that currently resolve into this custom surface.

- `echo-reply`
- `echo-request`
- `icmp-v6`
- `icmp6`
- `icmpv6-echo`
- `icmpv6_echo`
- `ping6`
- `ping6-check`

<!-- gewyvern:entry-aliases:end -->
