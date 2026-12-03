# HTTP/2 stream outcomes

Use this on a Linux client that opens a **new**, plaintext, prior-knowledge
HTTP/2 connection over IPv4 loopback. Start the observer before the client,
wait for `capture-http2: ready`, then initiate traffic in the specified
non-root cgroup v2 directory:

```sh
gewyvern capture-http2 --capture-cgroup /sys/fs/cgroup/my-client \
  --capture-tcp-port 8080 --capture-seconds 30 --json
```

Each connection contains observed server events in wire order:

| Event | What it establishes |
| --- | --- |
| `end_stream` | The server finished its sending direction on this stream, in DATA or HEADERS. It does not establish HTTP success. |
| `rst_stream` | The server reset this particular stream with the reported numeric error code. Other streams are independent. |
| `push_promise` | The server reserved `promised_stream_id` from `parent_stream_id`. This is not a response, delivery, acceptance or end on either stream. |
| `goaway` | The server signalled connection shutdown with a last stream ID and error code. It is not a per-stream verdict or evidence of TCP close. |

By default only the server direction is attached. To distinguish who reset a
stream, add `--client-resets` to the same command. Wait for the ready signal
before opening the socket: both directions must see their TCP handshake.
The opt-in report has kind `http2_stream_directions`; each socket contains
`server.events` and `client.events`. The latter contains **only** observed
outgoing RST_STREAM frames. Error code 8 means CANCEL. An empty list is not
evidence that the client did nothing, and an ordinary TCP close is never an
HTTP/2 cancellation. Ordering is meaningful within, not across, the two lists.

The observer checks for initial SETTINGS in each enabled direction and
also checks the client's fixed 24-byte preface when capturing outbound.
It does not decode HPACK, copy DATA, or read GOAWAY debug bytes.
For a HEADERS or PUSH_PROMISE frame with continuations, the observer waits
for the final same-stream CONTINUATION, including its last payload byte.
Only END_STREAM on the opening HEADERS can produce a headers-end event.
A framed direction with at least one completed multi-frame header block also
reports `continued_header_blocks`: this counts blocks, not fragments or HTTP
requests. No header bytes are retained. An unfinished block is
`partial_frame`; an orphan, interleaving frame or wrong stream is
`malformed_frame`. These are framing observations, not HPACK validation.
For server push, the observer reads the four-byte promised ID, masks its
reserved bit, and checks for an odd parent and a new, increasing, nonzero
even promised ID. Continuations belong to the **parent**, not the promised
stream. A complete promise consumes one event slot, regardless of fragmentation.
A later reset or end on the promised stream is a separate event. Client-originated
promises are malformed when egress is observed. The observer does not check
the parent's full lifecycle or promised request semantics.

### Was push enabled?

Add `--push-settings` to include both directions and a per-socket
`push_settings` object (report kind `http2_push_settings`). Each client
non-ACK SETTINGS frame occupies one round, even when empty or unrelated.
`client_frames[].enable_push` is null for no change, false for disable and
true for enable. Within a frame the last valid change wins. No other setting
values are exported. An invalid ENABLE_PUSH value makes that direction malformed.

Each promise carries the number of server ACKs that preceded it on the wire.
Compare its `evidence` (`default_enabled`, `acknowledged_enabled`, or
`acknowledged_disabled`) with the **acknowledged** state at that round, not
the final `advertised_enabled` value. A disable that was merely sent is not
proof of a violation. This reports the last confirmed state; it does not
timestamp or infer when the server internally applied an unacknowledged change.
See [SETTINGS synchronization](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.5.3).

This option tracks at most 16 client SETTINGS frames and 16 server ACKs per
socket, independent of the 24 event slots. Missing or incomplete directions
yield `unavailable`; an excess ACK without a matching observed client frame
yields `unmatched_ack`. Both return incomplete (exit 3) without a joined
verdict. Independently framed events remain available. The two older modes do
not apply this negotiation limit or emit this diagnostic.

For PADDED DATA and HEADERS, only the one-byte pad length is read. The
observer checks that it fits in the declared payload, then skips the content
and padding without reading either. It does not verify padding octets are
zero. A frame is complete only after the trailing padding arrives.
When padding was observed in a fully framed direction, `padded_frames`
counts the completed DATA and HEADERS frames separately, not padding bytes.
A padded PUSH_PROMISE additionally contributes to `padded_frames.push_promise`;
its padding cannot overlap the promised ID.
A PADDED flag with a zero pad length counts; ordinary frames do not.
For HEADERS carrying the [legacy PRIORITY flag](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.2),
the five-byte prefix must fit **in addition to** the pad length and any
trailing padding. A fully framed direction optionally reports
`priority_headers`, the count of completed HEADERS with this flag. Neither
standalone PRIORITY frames nor CONTINUATION frames increment it. The
observer skips the dependency and weight fields; it does not validate a
dependency tree, reconstruct scheduling, or interpret newer priority signals.
Do not use it on TLS, HTTP/1.1
Upgrade, or to infer gRPC method/status. See [HTTP/2 framing](https://www.rfc-editor.org/rfc/rfc9113.html#section-6).

Limits: 64 new sockets per direction, 24 retained events per socket per direction, and frames up
to 16,384 bytes. Unknown extension frames
are skipped by length. Exit 3 means incomplete: a partial, unsupported,
over-budget or discontinuous direction does not export a trusted event prefix.
Its peer direction can still have independently verified events. A missing
direction is reported as `not_observed`, not as a clean empty list.
A framed connection with no terminal event is not evidence of failure.

## Linux qualification

The opt-in integration target requires cgroup v2, eBPF privileges, node and
setpriv. For priority, push and push-settings interop, the test client additionally needs
the system Python 3 with hyper-h2 and hyperframe. None of these peers is a
product dependency. Build
`cargo test --locked --all-features -p gewyvern --test production_capture_linux_tdd --no-run`,
then run the emitted test binary with eBPF privileges, passing
`http2:: --ignored --test-threads=1` and setting `GEWY_H2_OUT`,
`GEWY_H2_DUPLEX_OUT`, `GEWY_H2_PRIORITY_OUT`, `GEWY_H2_PUSH_OUT`, `GEWY_H2_SETTINGS_OUT` and `GEWY_H2_BOUNDARY_OUT` to distinct, not-yet-existing
output directories.
Both real peers run unprivileged; only the client enters the capture cgroup.

The [qualification record](fixtures/gewyvern_http2_linux_x86_64_20261203.json)
separates real nghttp2 multiplexing from controlled wire fixtures for split
frames, truncation, incomplete field blocks and event limits.
The [bidirectional qualification](fixtures/gewyvern_http2_client_resets_linux_x86_64_20261203.json)
reverses the initiator of CANCEL on the same stream number in two independent
sessions. A controlled client separately sends a reset-shaped DATA payload,
a real reset split byte by byte, a truncated reset, and a bad client preface.
The [continued-header qualification](fixtures/gewyvern_http2_continuation_linux_x86_64_20261203.json)
uses a real request and a bodyless 204 response with 24,017-byte field values.
It supersedes the original fixture's `unsupported_type` expectation for an
unfinished unpadded HEADERS block: it is now `partial_frame` unless a framing
violation is observed.
The [padding qualification](fixtures/gewyvern_http2_padding_linux_x86_64_20261203.json)
compares real padded request/response traffic with the binary values checked
by both peers. Separate framing fixtures cover zero and maximum padding,
truncated frames, impossible lengths, continuations and the last event slot.
The [priority qualification](fixtures/gewyvern_http2_priority_linux_x86_64_20261203.json)
compares an unmodified hyper-h2 request with the same HPACK block deliberately
padded and split using hyperframe. A real Node server verifies the request
field, and the client verifies the response body and sibling reset in both cases.
The [server push qualification](fixtures/gewyvern_http2_push_linux_x86_64_20261203.json)
compares the two PUSH_PROMISE events with hyper-h2's own parent/child IDs,
a client cancellation before response, and independently verified parent and
pushed response bodies. Wire fixtures check the boundary cases without
relying on a real server to emit invalid frames.
The [push-settings qualification](fixtures/gewyvern_http2_push_settings_linux_x86_64_20261203.json)
checks disable, an unrelated SETTINGS frame, then re-enable with both real peers.
Byte-transport fixtures separately check promises either side of an ACK,
unmatched ACKs, split settings, invalid values and the 16-round bound.
