# HTTP/2 stream outcomes

Already have a JSON report? Use the [offline HTTP/2 reader](http2-evidence.md)
to inspect streams, resets and flow accounting without starting a capture.
No mode records request starts or provides a joint order across directions.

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

### Why did a successful request produce an incomplete report?

TCP may deliver the application a complete response even if the observer sees a
repeated byte range. This observer does not reassemble overlaps: exit 3 and
`sequence_discontinuity` withhold the affected direction's events and totals.
`sequence_context` describes the **first** rejected TCP segment: signed
`delta_from_expected` (segment start minus next expected sequence, modulo
2^32 interpreted as signed), `payload_octets`, numeric `tcp_flags`, and the
previously observed `previous_close_flags` (FIN/RST bits, zero if neither).
It contains neither payload nor absolute sequence numbers. A negative delta
alone does not prove retransmission or its cause.

In the [Linux baseline reproduction](fixtures/gewyvern_http2_sequence_context_linux_x86_64_20261203.json)
the CLI reported -13 with 13 payload octets; an independent TCP header trace
showed the same 13-byte range twice before FIN. The earlier baseline failure
had no such trace. In the [controlled forward-gap check](fixtures/gewyvern_http2_forward_gap_linux_x86_64_20261203.json),
only the first server DATA write was delayed. The next segment started 25
bytes ahead of the expected sequence. The client still received the whole
response; the CLI withheld server frames but retained the client's 13-byte
request DATA and END_STREAM. A positive delta describes a gap **at observation
time**, not proof of permanent packet loss.

In the [two-socket qualification](fixtures/gewyvern_http2_socket_isolation_linux_x86_64_20261203.json),
both simultaneous connections used the same server port and stream ID 1. A
gap on one response made the **report** incomplete, not every direction:
its request and both directions on the other socket remained framed. Match
the socket cookie first, then inspect each direction's `outcome`. Do not use
the stream ID alone across connections or discard all rows on exit 3.

The [tuple-reuse check](fixtures/gewyvern_http2_tuple_reuse_linux_x86_64_20261203.json)
goes one step further: after a graceful close the next connection uses **both
of the same endpoints** and stream ID 1. The two socket cookies still identify
different lifetimes within one capture. The healthy row remains complete
whether the earlier or later connection had the gap. Do not merge rows by
address, port and stream ID, or assume their output order is chronological.

The [abortive-close check](fixtures/gewyvern_http2_abort_reuse_linux_x86_64_20261203.json)
shows why `framed` and exit 0 do **not** mean the response completed. When
TCP reset between frames, the client received 16 DATA octets but no END_STREAM;
the CLI reported exactly that DATA, without inventing an HTTP/2 RST_STREAM.
When reset interrupted the next DATA after its header and three payload
octets, the CLI reported `partial_frame` and exit 3. It withheld **all**
events and accounting in that direction, including the earlier complete DATA.
Neither case affected the reconnect on the same tuple. The client socket,
not the CLI outcome, established that the close was a TCP reset.

To run the transport regressions, set `GEWY_H2_SEQ_OUT` (duplicate),
`GEWY_H2_GAP_OUT` (single-socket controls), `GEWY_H2_PAIR_OUT`
(simultaneous sockets), `GEWY_H2_TUPLE_OUT` (graceful reuse), and
`GEWY_H2_ABORT_OUT` (reset followed by reuse) to
distinct fresh directories and pass
`http2_transport:: --ignored --test-threads=1` to the privileged Linux test
binary. These checks need Node, python3-h2, `ip`, `tc netem` and permission to create a network namespace;
only the fresh namespace's loopback is configured.

Python/hyper-h2 is an independent test peer, not a CLI dependency. The Rust
harness selects the scenario, starts the unprivileged peer and compares its
measurements to the CLI report. Extend existing scenarios using the shared
peer entry point rather than adding another interpreter launch or socket setup.

For empty DATA, padding and dynamic initial-window tests, edit the
[Rust peer steps](../tests/production_capture_linux_tdd/http2_credit_steps.rs)
and the corresponding [DATA/padding](../tests/production_capture_linux_tdd/http2_window.rs)
or [window-resize assertions](../tests/production_capture_linux_tdd/http2_initial_window.rs).
The [two-stream steps](../tests/production_capture_linux_tdd/http2_credit_pair_steps.rs)
and their [CLI checks](../tests/production_capture_linux_tdd/http2_multistream.rs)
contrast exhausting one stream with exhausting their shared connection.
The [POST half-close steps](../tests/production_capture_linux_tdd/http2_credit_duplex_steps.rs)
leave the request open at HEADERS. Their [duplex checks](../tests/production_capture_linux_tdd/http2_halfclose.rs)
compare client sends to server receipts and server sends to client receipts.
A sender tries one byte before and after the opposite direction ends; only
the subsequent grant lets it finish.
The shared hyper-h2 adapter executes the steps; it does not calculate expected
window sizes. Each peer records its own sends or refusals with its
pre-write connection, stream and effective credit and its post-write
connection credit. At the selected steps the sender samples the connection,
each stream's own credit, and the credit it can actually use. For example, a
stream grant can increase the second reading while the third stays at zero
because the connection is exhausted.
The receiver records stream ID, body and flow-controlled lengths, END_STREAM
and PING acknowledgements from actual received events. Compare both to the
CLI: a locally refused write is **not** a wire event, and a grant to one
stream is not a change to the initial window for all streams.

### Did either peer advertise more receive credit?

Look for `window_updates` on a framed direction. The default observer sees
server grants (credit for the client to send); add `--client-resets` to see
client grants as well. `connection` counts stream ID zero; `streams` aggregates
all nonzero IDs, **not** a particular stream. Each observed scope reports
`frames` and `increment_octets` (an exact decimal string). An unobserved
scope is omitted. Outside `--stream-flow`, grants do not consume event slots.

For example, `client.window_updates.streams = {"frames":2,"increment_octets":"18"}`
means the client advertised 18 more octets of stream credit in two frames.
It does **not** mean that 18 bytes arrived or remain available. The two scopes
are independent and must not be added together. The observer does not track
per-stream balances, stall duration, or its cause. Initial-window advertisements
are available separately in `--stream-flow`.
See [HTTP/2 flow control](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.9).
A zero increment is malformed; an incomplete update withholds that direction's
summary and events rather than reporting a trusted prefix.

### How much credit did DATA consume?

On a framed direction, `data_accounting` counts complete DATA frames sent in
**that** direction, across streams. For example:

```json
{"frames":3,"flow_controlled_octets":"49","data_octets":"34","padding_overhead_octets":"15"}
```

The flow-controlled total is the DATA payload length, not TCP bytes: it
excludes the nine-byte frame header. Padding overhead includes the Pad Length
byte even if its value is zero. The remainder is the length of application
data; the observer never reads that data. Byte totals are exact decimal
strings. No DATA means the field is absent; a complete empty DATA counts as
one frame, even if all byte totals are zero. A truncated or otherwise
incomplete direction exports no DATA totals. Outside `--stream-flow`,
nonterminal DATA does not use an event slot. Like grants, these totals do not establish a stream's
remaining credit or why a sender paused. See [DATA framing](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.1).

### Which stream made progress?

For a short reproduction on a multiplexed connection, add `--stream-flow`
to the command above. The `http2_stream_flow` report contains two ordered
event lists per socket. In this mode:

| Event | What to compare |
| --- | --- |
| `server.events: data` | The stream ID, application length, flow-controlled length (including padding), and END_STREAM flag of a server frame. Client DATA uses the same fields in `client.events`. |
| `client.events: window_update` | Credit the client granted the **server**: stream ID 0 is connection credit; a nonzero ID grants credit only to that stream. Server grants work in reverse. |
| `client.events: settings_initial_window_size` | The client advertised a new initial **stream** window for the server. `initial_window_octets` is the absolute setting; `delta_octets` is the signed difference from the preceding advertisement in this direction (default 65,535). Server advertisements are independent. |

For example, lowering the setting from 32 to 10 yields a delta of -22.
A stream with 8 bytes left then has -14; a grant of 14 only gets it to zero,
while a grant of 15 lets it send one byte if the connection also has credit.
The setting does not change connection credit or increment `window_updates`.
Every occurrence takes one slot, even a repeated value (delta zero).
An ACK is not another advertisement. Neither an advertisement nor a delta
proves when the peer applied it. See [changes to active stream windows](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.9.2).

A DATA frame ending a stream has `end_stream: true` **on the same event**.
Per-frame lengths and increments are integers; aggregate byte totals remain
decimal strings. All retained events share the 24-slot limit per direction.
The 25th event yields `limit_reached` and exit 3; incomplete directions do
not publish their first 24 events as a complete trace. Use aggregate mode
for longer captures. This diagnostic is bidirectional and cannot be combined
with `--push-settings`.

The two directions have no shared event clock. To prove one flow was actually
blocked, check the sender's available window and order the grant with a peer
acknowledgement. A gap between two DATA events alone is not proof of a stall.
See [HTTP/2 stream and connection windows](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.9.1).

### Frame validation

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
setpriv. Priority, push, push-settings and flow-control interop additionally need
the system Python 3 with hyper-h2 and hyperframe. None of these peers is a
product dependency. In the source checkout, set `CARGO_TARGET_DIR` to this
run's dedicated build directory and use `cargo protocol-qualify-build`.
This builds only the requested integration target and its CLI using the
locked, non-incremental `lean` profile. Run **the exact test executable Cargo
prints** with eBPF privileges, passing
`http2:: --ignored --test-threads=1` and setting `GEWY_H2_OUT`,
`GEWY_H2_DUPLEX_OUT`, `GEWY_H2_TRAILERS_OUT`, `GEWY_H2_INTERIM_OUT`,
`GEWY_H2_PRIORITY_OUT`, `GEWY_H2_PUSH_OUT`, `GEWY_H2_SETTINGS_OUT`,
`GEWY_H2_WINDOW_OUT`, `GEWY_H2_DATA_OUT`, `GEWY_H2_MULTI_OUT`, `GEWY_H2_CONN_OUT`,
`GEWY_H2_INITIAL_OUT`, `GEWY_H2_REGROW_OUT`, `GEWY_H2_HALFCLOSE_OUT`, `GEWY_H2_REQUEST_END_OUT`,
`GEWY_H2_EMPTY_END_OUT`, `GEWY_H2_PAD_CREDIT_OUT`, `GEWY_H2_PAD_CONN_OUT`
and `GEWY_H2_BOUNDARY_OUT` to distinct, not-yet-existing
output directories.
Both real peers run unprivileged; only the client enters the capture cgroup.
After verifying the reports, follow the [qualification retention steps](development.md#linux-qualification-storage)
before starting a fresh run.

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

**Response trailers after DATA.** A server can send a complete body without
ending the stream in DATA. In the [unprivileged wire control](../tests/http2_trailer_wire_tdd.rs),
stream 1 is cancelled while stream 3 receives 17 body octets, then a trailer.
For both the 18-byte and 24,017-byte trailer values, the opening trailer
HEADERS carries END_STREAM. Only the long block needs CONTINUATION before it
is complete. The client checks the value before accepting end-of-stream.
This control passed on Linux 7.0.0-44-generic with Node 22.22.1. Repeat it
with `cargo test --locked --profile lean --test http2_trailer_wire_tdd -- --ignored`.
It observes only the fixture sockets, not the collector. The separate
[privileged CLI run](fixtures/gewyvern_http2_trailers_linux_x86_64_20261207.json)
of `http2::response_trailers_end_after_body` passed both cases. Each CLI
report counted a single DATA frame (17 octets), the sibling reset on stream 1,
and one stream-3 end on HEADERS, not DATA. Only the long case reported
`continued_header_blocks: 1`. Both CLI runs exited 0. A HEADERS end alone
does not identify the fields as trailers; the peer establishes that distinction.

**Informational responses before cancellation or completion.** A `103`
does not end a response ([RFC 9113, section 8.1](https://www.rfc-editor.org/rfc/rfc9113.html#section-8.1)).
In the [Linux CLI qualification](fixtures/gewyvern_http2_interim_linux_x86_64_20261207.json),
the client received one hint on stream 1, then cancelled before any final
response. On stream 3 it received two hints, the second with a 24,017-byte
field value. The client checked the status sequence and body; the collector
did not decode or export the status codes. In each of two independent runs,
the CLI saw one client CANCEL on stream 1, one continued server field block,
and exactly one server END_STREAM on stream 3: DATA (17 octets) for the
final 200, or HEADERS (no DATA) for the final 204. To repeat just these
cases, run `http2::informational_headers_are_not_terminal_events --exact --ignored`
in the privileged integration test executable, with a fresh `GEWY_H2_INTERIM_OUT`.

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
The [flow-control qualification](fixtures/gewyvern_http2_window_linux_x86_64_20261203.json)
exhausts a 16-octet stream window, confirms via a PING round trip that
connection-only credit does not reopen the stream, then verifies an exact
18-octet continuation after two stream grants. Only the peers check the body.
The [DATA accounting qualification](fixtures/gewyvern_http2_data_linux_x86_64_20261203.json)
compares the CLI with the peer's flow-controlled length for a padded upload
and a response containing padding-only DATA and a zero pad length.
The [two-stream qualification](fixtures/gewyvern_http2_multistream_linux_x86_64_20261203.json)
runs the same exchange in both report modes. Stream 3 finishes while stream 1
has zero credit; only after that does the client grant stream 1 enough credit
to finish. Both peers check progress independently of the collector.
The [connection-window qualification](fixtures/gewyvern_http2_connection_window_linux_x86_64_20261203.json)
reverses the bottleneck. Streams 1 and 3 consume the initial 65,535 bytes
between them, leaving both stream windows positive. A stream-1 grant of 19
cannot unblock either sender; a later connection grant of 13 is shared
between the two streams (5 and 8 bytes). The CLI sees both grants and six DATA
frames. Only the sender can attest to its two locally refused writes.
The [dynamic initial-window qualification](fixtures/gewyvern_http2_initial_window_linux_x86_64_20261203.json)
lowers the setting with both streams open and verifies refusals at -14, -1
and zero, sibling progress, and a successful one-byte send at +1.
Earlier flow fixtures predate the explicit SETTINGS events; their DATA and
grant expectations remain covered by the regression tests.
The [SETTINGS-only regrowth qualification](fixtures/gewyvern_http2_settings_regrow_linux_x86_64_20261203.json)
raises the initial size from 10 to 23, 24 and 25 without a WINDOW_UPDATE.
Stream 1, which already spent 24 bytes, resumes only at 25. When stream 5
opens at 23 it starts with all 23 bytes, while stream 3, which already spent
7, has 16 left. The CLI records the adjustments and subsequent DATA; the
sender independently verifies each balance.
The [half-closed POST qualification](fixtures/gewyvern_http2_halfclose_linux_x86_64_20261203.json)
keeps both directions of stream 1 active. After the server shrinks the upload
window to -14, the client grows the response window and receives the complete
24-byte response. Its upload is still blocked after the response END_STREAM.
Only a later server stream grant of 15 permits the final upload byte. Read each
END_STREAM as closing the sender's half, not both halves. The report shows the
frames; the two refused sends are known only from the client.
The [reverse half-close qualification](fixtures/gewyvern_http2_request_end_linux_x86_64_20261203.json)
exhausts the 16-byte response window first. Even after receiving the final
request DATA, the server cannot send one more byte: stream credit is zero,
while connection credit remains 65,519. The CLI shows the client ending the
request and then granting 7 bytes to stream 1, not to the connection. The
server sends exactly those 7 bytes and ends the response. This is the
half-closed stream behavior described in [RFC 9113, Section 5.1](https://www.rfc-editor.org/rfc/rfc9113.html#section-5.1).
The [empty DATA qualification](fixtures/gewyvern_http2_empty_end_linux_x86_64_20261203.json)
spends all 16 bytes of response stream credit. A one-byte send fails locally,
but unpadded empty DATA ends the response without a grant. The client observes
one end and the connection still answers PING. The CLI counts **two DATA frames
but only 16 body and flow-controlled bytes**: the last frame adds one frame
and zero bytes, not the size of its wire header.
In the [padding-only qualification](fixtures/gewyvern_http2_pad_credit_linux_x86_64_20261203.json),
both response DATA frames have **zero body bytes**. With the PADDED flag set,
Pad Length 0 needs one byte of credit; Pad Length 255 needs 256. The real
sender refuses each frame when one byte short. The CLI records flow lengths
1 and 256, with END_STREAM only on the second: 257 bytes of padding overhead,
none of it response content. This includes the one-byte Pad Length field in
each frame as required by [RFC 9113, Section 6.1](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.1).
The [connection-credit counterpart](fixtures/gewyvern_http2_pad_conn_linux_x86_64_20261203.json)
leaves 255 connection bytes but 4,720 stream bytes. A stream grant of 17
does not admit the final 256-byte, padding-only DATA; a connection grant of
just one byte does. The CLI distinguishes the two grants by stream ID (1 vs. 0)
and reports five DATA frames: 65,280 body bytes and 256 bytes of padding
overhead. Only the sender can attest to the two refused writes.
