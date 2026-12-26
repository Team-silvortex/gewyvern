# Reference: gRPC Protocol Surface

Use this page for prepared plaintext HTTP/2 request and response facts.

Default entry: `call`

Protocol aliases: `grpc-bidi`, `grpc-call`, `grpc-status`, `grpc-stream`,
`grpc-trailer`, `grpc-unary`, `grpc_bidi`, `grpc_call`, `grpc_status`,
`grpc_stream`, `grpc_trailer`, `grpc_unary`, `http2-rpc`, `http2_rpc`

## What This Shelf Covers

The [offline checks](../protocol-capability-map.md#rpc-and-stream-evidence)
use aligned, plaintext HTTP/2 frames on TCP 50051, 4317 or 443. A request
needs an odd client stream ID, POST, a scheme, a service/method path,
a supported gRPC content type and `te: trailers`. Only a small static and
non-Huffman literal [HPACK](https://www.rfc-editor.org/rfc/rfc7541.html)
subset is accepted. Each fact supplies one complete frame within 512 bytes.

- `call`: one complete length-prefixed message in each direction in the window.
- `stream`: messages in both directions, at least two in one direction.
- `status`: terminal HEADERS with a literal `grpc-status` from 0 through 16.
  Status zero qualifies too. This entry records presence, not the code.

Each entry requires matching request headers on the same connection and
stream, tracking at most 64 streams. These are [gRPC framing](https://github.com/grpc/grpc/blob/master/doc/PROTOCOL-HTTP2.md)
candidates. No TLS decryption, HPACK dynamic state, fragmented messages,
retransmission deduplication or schema inference. A single exchange does not
prove a unary service definition.

For a separate, ordered metadata trace, see [offline gRPC
diagnosis](../grpc-evidence.md). It can distinguish HTTP 200 from an
explicit nonzero RPC status and follow message boundaries across DATA
frames. The fixture entries above do not supply that trace.

## gRPC Surface Map

### Unary Call

- [docs/book/reference-grpc-call-surface.md](reference-grpc-call-surface.md)
  Client call setup and request/response message exchange.

Typical entries:

- `call`

### Status Trailer

- [docs/book/reference-grpc-status-surface.md](reference-grpc-status-surface.md)
  Presence of a terminal status on the matching stream.

Typical entries:

- `status`

### Streaming RPC

- [docs/book/reference-grpc-stream-surface.md](reference-grpc-stream-surface.md)
  Repeated message envelopes, including multiple messages in a DATA frame.

Typical entries:

- `stream`

## Reading Order

1. [docs/book/reference-protocol-surface.md](reference-protocol-surface.md)
2. [docs/book/reference-grpc-surface.md](reference-grpc-surface.md)
3. one narrower gRPC subpage
4. [docs/book/reference-ir-lowering.md](reference-ir-lowering.md)
