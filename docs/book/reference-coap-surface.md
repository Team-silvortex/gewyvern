# Reference: CoAP Surface

Read this page after the generic protocol surface when the runtime path is a
CoAP request/response exchange over UDP.

Use it for:

- `coap` family lookup
- default entry selection for `get`
- separating read-style lookup from write-style resource mutation
- package aliases such as `coap-post`, `coap_post`, `coap-put`, `coap_put`, `coap-delete`, and `coap_delete`

Primary subpages:

- [docs/book/reference-coap-get-surface.md](docs/book/reference-coap-get-surface.md)
- [docs/book/reference-coap-write-surface.md](docs/book/reference-coap-write-surface.md)

Current canonical entries:

- `get` as the default entry
- `post`
- `put`
- `delete`

Default entry: `get`

These [offline fixtures](../protocol-capability-map.md#udp-message-evidence)
pair a confirmable request with its piggybacked acknowledgment on one
client socket. Both Message ID and token must match. This subset does
not handle a separate response after an empty ACK or verify the peer.

## Offline Timing

All four entries declare the same GewyLang matching policy:

```gewy
|> transaction :coalesce, overflow: :drain_known
|> key :local_port, :coap_message_id, :coap_token
|> timing timeout_ms: 1000
```

Run the synthetic demo without a network peer:

```sh
gewyvern --protocol coap --entry get
gewyvern --protocol coap --entry post --summary-only --json
gewyvern --protocol coap --entry put --summary-only --json
gewyvern --protocol coap --entry delete --summary-only --json
```

Each demo observes requests A and B on one socket, then replies B and A.
The two completions take 10 ms and 30 ms respectively. These are fixture
timestamps, not measurements of a service. The 1 s threshold is an
observation policy, not a protocol retransmission timer.

A repeated pending key counts once as `coalesced` and contributes no
single-attempt latency. Different tokens with the same Message ID remain
separate. On the 65th distinct outstanding key the program stops admitting
new requests, but still matches replies and retries for pending keys. This
is an explicit [program choice](../dsl-reference.md#completion-policies),
not a CoAP rule. If your custom CoAP program relied on the former host
default, append `, overflow: :drain_known` to its transaction step and
recompile. Without it, matching stops on overflow.

The [partition example](../examples/coap-partition.gewy) tracks
Message ID only and is not a replacement for the shipped exchange policy.
See [timing and truncation](../export-format.md#program_timing).

Read in this order:

1. [docs/book/reference-protocol-surface.md](docs/book/reference-protocol-surface.md)
2. [docs/book/reference-coap-surface.md](docs/book/reference-coap-surface.md)
3. one exact CoAP subpage
4. [docs/book/reference-ir-lowering.md](docs/book/reference-ir-lowering.md)
